//! The built-in image registry. Zot stores the images, Kuiper hands out the tokens Zot checks:
//! users authenticate with personal access tokens, app pods with a pull secret per app, and
//! Kuiper signs its own tokens for listing, protecting and deleting images.
use std::sync::Arc;

use aide::{
  OperationIo,
  axum::{ApiRouter, routing::get_with},
};
use axum::{Extension, Json, extract::FromRequestParts};
use centaurus::{backend::auth::jwt_auth::JwtAuth, bail, db::init::Connection, error::Result};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::sync::Notify;

use crate::{apps::Kube, config::Config};

pub mod cleanup;
mod images;
mod key;
mod token;
mod tokens;
pub mod zot;

/// Prefix of the tags that keep images Kuiper still needs from Zot's garbage collection.
pub const PROTECT_PREFIX: &str = "kuiper-";
/// Lifetime of the registry tokens in seconds.
const TOKEN_LIFETIME: i64 = 300;

/// The token endpoint has no rate limit: nodes pulling many images ask it often, and access
/// tokens are too long to guess.
pub fn router() -> ApiRouter {
  ApiRouter::new()
    .merge(token::router())
    .api_route("/info", get_with(info, |op| op.id("registryInfo")))
    .nest("/tokens", tokens::router())
    .nest("/images", images::router())
}

/// The registry settings and signing key, `None` if the registry is off.
#[derive(Clone, FromRequestParts, OperationIo)]
#[from_request(via(Extension))]
pub struct RegistryState(pub Option<Registry>);

impl RegistryState {
  pub fn get(&self) -> Result<&Registry> {
    match &self.0 {
      Some(registry) => Ok(registry),
      None => {
        bail!(NOT_FOUND, "the registry is disabled");
      }
    }
  }
}

#[derive(Clone)]
pub struct Registry(Arc<Inner>);

struct Inner {
  host: String,
  service: String,
  keep_deploys: usize,
  keep_days: i64,
  key: jsonwebtoken::EncodingKey,
  zot: zot::Zot,
  /// Wakes the cleanup early, e.g. after an app was deleted.
  cleanup: Notify,
}

impl Registry {
  pub fn host(&self) -> &str {
    &self.0.host
  }

  pub fn service(&self) -> &str {
    &self.0.service
  }

  pub fn zot(&self) -> &zot::Zot {
    &self.0.zot
  }

  pub fn keep(&self) -> cleanup::Keep {
    cleanup::Keep {
      deploys: self.0.keep_deploys,
      days: self.0.keep_days,
    }
  }

  /// Runs the cleanup soon.
  pub fn trigger_cleanup(&self) {
    self.0.cleanup.notify_one();
  }

  /// Digest of an image of this registry, asked directly at the registry.
  pub async fn resolve(&self, repo: &str, image: &str) -> Result<String> {
    if let Some(digest) = crate::k8s::registry::digest_of(image) {
      return Ok(digest.into());
    }
    let tag = image
      .rsplit_once(':')
      .filter(|(_, tag)| !tag.contains('/'))
      .map_or("latest", |(_, tag)| tag);
    match self.zot().manifest(self, repo, tag).await? {
      Some(manifest) => Ok(manifest.digest),
      None => {
        bail!(
          NOT_FOUND,
          format!("image {image} not found in the registry")
        );
      }
    }
  }

  /// The repository of an image on this registry, `None` for images elsewhere.
  pub fn repository(&self, image: &str) -> Option<String> {
    repository(image, &self.0.host)
  }
}

/// The repository of `image` if it is on `host`: `host/web/api:1@sha256:..` is `web/api`.
pub fn repository(image: &str, host: &str) -> Option<String> {
  let path = image.strip_prefix(host)?.strip_prefix('/')?;
  let path = path.split_once('@').map_or(path, |(p, _)| p);
  let path = match path.rsplit_once(':') {
    Some((p, tag)) if !tag.contains('/') => p,
    _ => path,
  };
  (!path.is_empty()).then(|| path.to_string())
}

/// A repository name of the distribution spec: lowercase path components separated by `/`,
/// each made of alphanumerics joined by `.`, `_`, `__` or dashes.
pub fn valid_repository(name: &str) -> bool {
  name.len() <= 255 && name.split('/').all(valid_component)
}

fn valid_component(part: &str) -> bool {
  let alnum = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
  let starts_ends = part.starts_with(alnum) && part.ends_with(alnum);
  // the runs between alphanumerics are the separators
  starts_ends
    && part
      .split(alnum)
      .filter(|sep| !sep.is_empty())
      .all(|sep| matches!(sep, "." | "_" | "__") || sep.chars().all(|c| c == '-'))
    && part
      .chars()
      .all(|c| alnum(c) || matches!(c, '.' | '_' | '-'))
}

/// A sha256 digest, the only kind Kuiper deletes.
pub fn valid_digest(digest: &str) -> bool {
  digest
    .strip_prefix("sha256:")
    .is_some_and(|hex| hex.len() == 64 && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')))
}

/// The app a repository belongs to: `web` and `web/*` belong to app `web`.
pub fn app_of(repository: &str) -> &str {
  repository.split('/').next().unwrap_or(repository)
}

pub async fn state(config: &Config, db: &Connection) -> Option<Registry> {
  if config.registry_host.is_empty() {
    return None;
  }
  let key = key::init(config, db)
    .await
    .expect("Failed to set up the registry key");
  Some(Registry(Arc::new(Inner {
    host: config.registry_host.clone(),
    service: config.registry_service.clone(),
    keep_deploys: config.registry_keep_deploys,
    keep_days: config.registry_keep_days,
    zot: zot::Zot::new(&config.registry_url),
    key,
    cleanup: Notify::new(),
  })))
}

/// Makes the registry available to the handlers and starts its cleanup.
pub fn layer(
  router: ApiRouter,
  registry: Option<Registry>,
  db: &Connection,
  kube: Kube,
) -> ApiRouter {
  if let Some(registry) = &registry
    && kube.client.is_some()
  {
    cleanup::spawn(registry.clone(), db.clone(), kube);
  }
  router.layer(Extension(RegistryState(registry)))
}

#[derive(Serialize, JsonSchema)]
struct RegistryInfo {
  /// Host of the registry for image names, `None` if it is disabled.
  host: Option<String>,
}

async fn info(_auth: JwtAuth, registry: RegistryState) -> Json<RegistryInfo> {
  Json(RegistryInfo {
    host: registry.0.map(|r| r.host().to_string()),
  })
}

#[cfg(test)]
mod test {
  use super::*;

  #[test]
  fn repository_of_image() {
    let host = "registry.example.com";
    assert_eq!(
      repository("registry.example.com/web:1", host).as_deref(),
      Some("web")
    );
    assert_eq!(
      repository("registry.example.com/web/api@sha256:a", host).as_deref(),
      Some("web/api")
    );
    assert_eq!(
      repository("registry.example.com/web/api:1@sha256:a", host).as_deref(),
      Some("web/api")
    );
    assert_eq!(
      repository("registry.example.com/web", host).as_deref(),
      Some("web")
    );
    assert_eq!(repository("ghcr.io/web:1", host), None);
    assert_eq!(repository("registry.example.comx/web:1", host), None);
    assert_eq!(repository("registry.example.com/", host), None);
    // a port is part of the host, not a tag
    assert_eq!(
      repository("localhost:5000/web:1", "localhost:5000").as_deref(),
      Some("web")
    );
  }

  #[test]
  fn repository_names() {
    for ok in ["web", "web/api", "a.b", "a_b", "a__b", "a--b", "web2/x-y.z"] {
      assert!(valid_repository(ok), "{ok}");
    }
    for bad in [
      "", "Web", "web/", "/web", "a..b", "a___b", "-a", "a-", "a/../b", "a b", "a:b",
    ] {
      assert!(!valid_repository(bad), "{bad}");
    }
  }

  #[test]
  fn digests() {
    assert!(valid_digest(&format!("sha256:{}", "a".repeat(64))));
    assert!(!valid_digest("sha256:abc"));
    assert!(!valid_digest(&format!("sha512:{}", "a".repeat(64))));
    assert!(!valid_digest(&format!("sha256:{}/x", "a".repeat(62))));
  }

  #[test]
  fn app_of_repository() {
    assert_eq!(app_of("web"), "web");
    assert_eq!(app_of("web/api"), "web");
  }
}
