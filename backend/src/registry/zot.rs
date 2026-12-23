//! A small client for the registry API Kuiper needs: tags, manifests, tagging and deleting.
//! Every call carries a token Kuiper signs for exactly the repository it touches.
use centaurus::{bail, error::Result};
use chrono::Utc;
use http::{HeaderMap, StatusCode, header};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Registry, TOKEN_LIFETIME};

/// Manifest types Kuiper reads, single images and multi-platform indexes.
pub const ACCEPT: &str = "application/vnd.oci.image.index.v1+json, \
  application/vnd.oci.image.manifest.v1+json, \
  application/vnd.docker.distribution.manifest.list.v2+json, \
  application/vnd.docker.distribution.manifest.v2+json";

#[derive(Clone)]
pub struct Zot {
  url: String,
  http: Client,
}

/// One entry of the `access` claim, see the distribution token spec.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Access {
  #[serde(rename = "type")]
  pub kind: String,
  pub name: String,
  pub actions: Vec<String>,
}

impl Access {
  pub fn repository(name: &str, actions: &[&str]) -> Self {
    Self {
      kind: "repository".into(),
      name: name.into(),
      actions: actions.iter().map(|a| a.to_string()).collect(),
    }
  }
}

#[derive(Serialize)]
struct Claims<'a> {
  iss: &'a str,
  sub: &'a str,
  aud: &'a str,
  iat: i64,
  nbf: i64,
  exp: i64,
  jti: String,
  access: &'a [Access],
}

/// Issuer of the tokens, the registry only accepts this one.
pub const ISSUER: &str = "kuiper";

impl Registry {
  /// A token for `sub` with the given access.
  pub fn sign(&self, sub: &str, access: &[Access]) -> Result<String> {
    sign(&self.0.key, &self.0.service, sub, access)
  }
}

pub fn sign(key: &EncodingKey, service: &str, sub: &str, access: &[Access]) -> Result<String> {
  let now = Utc::now().timestamp();
  let claims = Claims {
    iss: ISSUER,
    sub,
    aud: service,
    iat: now,
    nbf: now,
    exp: now + TOKEN_LIFETIME,
    jti: uuid::Uuid::new_v4().to_string(),
    access,
  };
  Ok(jsonwebtoken::encode(
    &Header::new(Algorithm::RS256),
    &claims,
    key,
  )?)
}

/// A manifest as the registry returned it.
pub struct Manifest {
  pub digest: String,
  pub media_type: String,
  pub body: Vec<u8>,
}

impl Manifest {
  pub fn json(&self) -> Value {
    serde_json::from_slice(&self.body).unwrap_or_default()
  }
}

#[derive(Deserialize)]
struct TagList {
  #[serde(default)]
  tags: Option<Vec<String>>,
}

impl Zot {
  pub fn new(url: &str) -> Self {
    Self {
      url: url.trim_end_matches('/').into(),
      http: Client::new(),
    }
  }

  fn token(registry: &Registry, repo: &str, actions: &[&str]) -> Result<String> {
    registry.sign(ISSUER, &[Access::repository(repo, actions)])
  }

  /// Tags of the repository, none if it does not exist.
  pub async fn tags(&self, registry: &Registry, repo: &str) -> Result<Vec<String>> {
    let res = self
      .http
      .get(format!("{}/v2/{repo}/tags/list", self.url))
      .bearer_auth(Self::token(registry, repo, &["pull"])?)
      .send()
      .await?;
    if res.status() == StatusCode::NOT_FOUND {
      return Ok(Vec::new());
    }
    let res = check(res).await?;
    Ok(res.json::<TagList>().await?.tags.unwrap_or_default())
  }

  /// The manifest of a tag or digest, `None` if it does not exist.
  pub async fn manifest(
    &self,
    registry: &Registry,
    repo: &str,
    reference: &str,
  ) -> Result<Option<Manifest>> {
    let res = self
      .http
      .get(format!("{}/v2/{repo}/manifests/{reference}", self.url))
      .header(header::ACCEPT, ACCEPT)
      .bearer_auth(Self::token(registry, repo, &["pull"])?)
      .send()
      .await?;
    if res.status() == StatusCode::NOT_FOUND {
      return Ok(None);
    }
    let res = check(res).await?;
    let headers = res.headers().clone();
    let body = res.bytes().await?.to_vec();
    Ok(Some(Manifest {
      digest: header_value(&headers, "docker-content-digest")
        .unwrap_or_else(|| reference.to_string()),
      media_type: header_value(&headers, header::CONTENT_TYPE.as_str()).unwrap_or_default(),
      body,
    }))
  }

  /// Puts the manifest under another tag.
  pub async fn tag(
    &self,
    registry: &Registry,
    repo: &str,
    tag: &str,
    manifest: &Manifest,
  ) -> Result<()> {
    let res = self
      .http
      .put(format!("{}/v2/{repo}/manifests/{tag}", self.url))
      .header(header::CONTENT_TYPE, &manifest.media_type)
      .bearer_auth(Self::token(registry, repo, &["pull", "push"])?)
      .body(manifest.body.clone())
      .send()
      .await?;
    check(res).await?;
    Ok(())
  }

  /// Deletes the image and all of its tags. A missing image is no error.
  pub async fn delete(&self, registry: &Registry, repo: &str, digest: &str) -> Result<()> {
    let res = self
      .http
      .delete(format!("{}/v2/{repo}/manifests/{digest}", self.url))
      .bearer_auth(Self::token(registry, repo, &["delete"])?)
      .send()
      .await?;
    if res.status() == StatusCode::NOT_FOUND {
      return Ok(());
    }
    check(res).await?;
    Ok(())
  }

  /// Size of an image: config and layers, of every platform for an index.
  pub async fn size(&self, registry: &Registry, repo: &str, manifest: &Manifest) -> Result<u64> {
    let json = manifest.json();
    if let Some(children) = json["manifests"].as_array() {
      let mut total = 0;
      for child in children {
        let Some(digest) = child["digest"].as_str() else {
          continue;
        };
        if let Some(child) = self.manifest(registry, repo, digest).await? {
          total += image_size(&child.json());
        }
      }
      return Ok(total);
    }
    Ok(image_size(&json))
  }
}

/// Config plus layers of a single-platform manifest.
pub fn image_size(manifest: &Value) -> u64 {
  let layers: u64 = manifest["layers"]
    .as_array()
    .map(|l| l.iter().filter_map(|l| l["size"].as_u64()).sum())
    .unwrap_or_default();
  layers + manifest["config"]["size"].as_u64().unwrap_or_default()
}

fn header_value(headers: &HeaderMap, name: &str) -> Option<String> {
  headers
    .get(name)
    .and_then(|v| v.to_str().ok())
    .map(Into::into)
}

async fn check(res: reqwest::Response) -> Result<reqwest::Response> {
  if res.status().is_success() {
    return Ok(res);
  }
  let status = res.status();
  let text = res.text().await.unwrap_or_default();
  bail!(BAD_GATEWAY, format!("registry answered {status}: {text}"));
}

#[cfg(test)]
mod test {
  use serde_json::json;

  use super::*;

  #[test]
  fn size_adds_config_and_layers() {
    let manifest = json!({
      "config": { "size": 10 },
      "layers": [{ "size": 100 }, { "size": 1000 }]
    });
    assert_eq!(image_size(&manifest), 1110);
    assert_eq!(image_size(&json!({})), 0);
  }

  #[test]
  fn access_serializes_like_the_spec() {
    let access = Access::repository("web/api", &["pull", "push"]);
    assert_eq!(
      serde_json::to_value(&access).unwrap(),
      json!({ "type": "repository", "name": "web/api", "actions": ["pull", "push"] })
    );
  }
}
