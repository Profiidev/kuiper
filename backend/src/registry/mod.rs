//! The built-in image registry. Zot stores the images, Kuiper hands out the tokens Zot checks:
//! users authenticate with personal access tokens, app pods with a pull secret per app, and
//! Kuiper signs its own tokens for listing, protecting and deleting images.
use std::sync::Arc;

use aide::{
  OperationIo,
  axum::{ApiRouter, routing::get_with},
};
use axum::{Extension, Json, extract::FromRequestParts};
use centaurus::{
  backend::{auth::jwt_auth::JwtAuth, middleware::rate_limiter::RateLimiter},
  bail,
  db::init::Connection,
  error::Result,
};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::sync::Notify;

use crate::{apps::Kube, config::Config};

pub mod cleanup;
mod images;
mod key;
pub mod token;
mod tokens;
pub mod zot;

/// Prefix of the tags that keep images Kuiper still needs from Zot's garbage collection.
pub const PROTECT_PREFIX: &str = "kuiper-";
/// Lifetime of the registry tokens in seconds.
const TOKEN_LIFETIME: i64 = 300;

/// The token endpoint has no rate limit: nodes pulling many images ask it often, and access
/// tokens are too long to guess.
pub fn router(rate_limiter: &mut RateLimiter) -> ApiRouter {
  ApiRouter::new()
    .merge(token::router(rate_limiter))
    .api_route("/info", get_with(info, |op| op.id("registryInfo")))
    .nest("/tokens", tokens::router())
    .nest("/images", images::router())
    .nest("/reservations", images::reservations_router())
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
  max_reservations: u64,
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
  pub fn max_reservations(&self) -> u64 {
    self.0.max_reservations
  }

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

/// An image of this registry that is not the app's own: app `web` may only use `host/web`.
pub fn foreign_image(image: &str, host: &str, app: &str) -> bool {
  repository(image, host).is_some_and(|repo| repo != app)
}

/// A repository Kuiper hands out: the name of an app, which owns only this one repository.
pub fn valid_repository(name: &str) -> bool {
  crate::apps::valid_name(name)
}

/// A sha256 digest, the only kind Kuiper deletes.
pub fn valid_digest(digest: &str) -> bool {
  digest
    .strip_prefix("sha256:")
    .is_some_and(|hex| hex.len() == 64 && hex.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')))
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
    max_reservations: config.registry_max_reservations,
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
    for ok in ["web", "a--b", "web2"] {
      assert!(valid_repository(ok), "{ok}");
    }
    // an app owns only the repository of its name, no nested ones
    for bad in [
      "",
      "Web",
      "web/api",
      "web/",
      "a.b",
      "a_b",
      "-a",
      "a-",
      "a b",
      "a:b",
      "providers",
    ] {
      assert!(!valid_repository(bad), "{bad}");
    }
  }

  #[test]
  fn apps_may_only_use_their_own_image() {
    let host = "r.io";
    assert!(!foreign_image("r.io/web:1", host, "web"));
    assert!(!foreign_image("ghcr.io/api:1", host, "web"));
    assert!(foreign_image("r.io/api:1", host, "web"));
    assert!(foreign_image("r.io/web/api:1", host, "web"));
  }

  #[test]
  fn digests() {
    assert!(valid_digest(&format!("sha256:{}", "a".repeat(64))));
    assert!(!valid_digest("sha256:abc"));
    assert!(!valid_digest(&format!("sha512:{}", "a".repeat(64))));
    assert!(!valid_digest(&format!("sha256:{}/x", "a".repeat(62))));
  }
}
