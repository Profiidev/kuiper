//! Secrets Kuiper writes itself: generated values, the webhook token and the values entered in
//! the UI. Existing values are never replaced by reconciles.
use std::collections::BTreeMap;

use base64::{Engine, prelude::BASE64_STANDARD};
use centaurus::error::Result;
use k8s_openapi::{ByteString, api::core::v1::Secret};
use kube::{
  Api, Client, Resource, ResourceExt,
  api::{ObjectMeta, Patch, PatchParams, PostParams},
};
use rand::{RngExt, distr::Alphanumeric};
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use super::{apply::MANAGER, crd::App, render::APP_LABEL};

pub const WEBHOOK_KEY: &str = "token";
/// Key of the docker config in a pull secret.
pub const DOCKER_CONFIG_KEY: &str = ".dockerconfigjson";

pub fn random(length: usize) -> String {
  let mut rng = rand::rng();
  (0..length)
    .map(|_| rng.sample(Alphanumeric) as char)
    .collect()
}

fn api(client: &Client, app: &App) -> Api<Secret> {
  Api::namespaced(client.clone(), &app.namespace().unwrap_or_default())
}

/// Keys of `wanted` that the secret does not have yet, with new random values.
pub fn missing(
  existing: &BTreeMap<String, ByteString>,
  wanted: &[(String, usize)],
) -> BTreeMap<String, String> {
  wanted
    .iter()
    .filter(|(key, _)| !existing.contains_key(key))
    .map(|(key, length)| (key.clone(), random(*length)))
    .collect()
}

/// Keys of the secret that are no longer wanted.
pub fn unwanted(
  existing: &BTreeMap<String, ByteString>,
  wanted: &[(String, usize)],
) -> Vec<String> {
  existing
    .keys()
    .filter(|key| !wanted.iter().any(|(w, _)| w == *key))
    .cloned()
    .collect()
}

/// Creates the secret, adds the keys it misses and removes keys no longer wanted. Existing
/// values of wanted keys stay as they are.
pub async fn ensure(
  client: &Client,
  app: &App,
  name: &str,
  wanted: &[(String, usize)],
) -> Result<()> {
  let api = api(client, app);
  match api.get_opt(name).await? {
    Some(secret) => {
      let data = secret.data.unwrap_or_default();
      let add = missing(&data, wanted);
      // null removes the key in a merge patch
      let remove: BTreeMap<String, ()> = unwanted(&data, wanted)
        .into_iter()
        .map(|key| (key, ()))
        .collect();
      if !add.is_empty() || !remove.is_empty() {
        api
          .patch(
            name,
            &PatchParams::default(),
            &Patch::Merge(json!({ "stringData": add, "data": remove })),
          )
          .await?;
      }
    }
    None if wanted.is_empty() => {}
    None => {
      let secret = Secret {
        metadata: metadata(app, name),
        string_data: Some(missing(&BTreeMap::new(), wanted)),
        ..Default::default()
      };
      api.create(&PostParams::default(), &secret).await?;
    }
  }
  Ok(())
}

fn metadata(app: &App, name: &str) -> ObjectMeta {
  ObjectMeta {
    name: Some(name.into()),
    labels: Some(BTreeMap::from([
      (
        "app.kubernetes.io/managed-by".to_string(),
        MANAGER.to_string(),
      ),
      (APP_LABEL.to_string(), app.name_any()),
    ])),
    owner_references: app.controller_owner_ref(&()).map(|o| vec![o]),
    ..Default::default()
  }
}

pub async fn read(client: &Client, app: &App, name: &str) -> Result<BTreeMap<String, String>> {
  let secret = api(client, app).get_opt(name).await?;
  Ok(
    secret
      .and_then(|s| s.data)
      .unwrap_or_default()
      .into_iter()
      .map(|(k, v)| (k, String::from_utf8_lossy(&v.0).into_owned()))
      .collect(),
  )
}

/// Replaces all values of the secret.
pub async fn write(
  client: &Client,
  app: &App,
  name: &str,
  values: BTreeMap<String, String>,
) -> Result<()> {
  let secret = Secret {
    metadata: metadata(app, name),
    data: Some(
      values
        .into_iter()
        .map(|(k, v)| (k, ByteString(v.into_bytes())))
        .collect(),
    ),
    ..Default::default()
  };
  api(client, app)
    .patch(
      name,
      &PatchParams::apply(MANAGER).force(),
      &Patch::Apply(&secret),
    )
    .await?;
  Ok(())
}

/// Creates the pull secret of the app for the registry at `host` with a random password. An
/// existing one keeps its password.
pub async fn ensure_pull(client: &Client, app: &App, name: &str, host: &str) -> Result<()> {
  let api = api(client, app);
  if api.get_opt(name).await?.is_some() {
    return Ok(());
  }
  let user = format!("app/{}", app.name_any());
  let password = random(40);
  let auth = BASE64_STANDARD.encode(format!("{user}:{password}"));
  let config =
    json!({ "auths": { host: { "username": user, "password": password, "auth": auth } } });
  let secret = Secret {
    metadata: metadata(app, name),
    type_: Some("kubernetes.io/dockerconfigjson".into()),
    string_data: Some(BTreeMap::from([(
      DOCKER_CONFIG_KEY.to_string(),
      config.to_string(),
    )])),
    ..Default::default()
  };
  api.create(&PostParams::default(), &secret).await?;
  Ok(())
}

/// Compares in constant time, so the token can not be guessed byte by byte. The digests have a
/// fixed length, so not even the length of the token leaks.
pub fn token_matches(expected: &str, given: &str) -> bool {
  let (a, b) = (Sha256::digest(expected), Sha256::digest(given));
  a.as_slice().ct_eq(b.as_slice()).into()
}

#[cfg(test)]
mod test {
  use super::*;

  #[test]
  fn random_has_length_and_varies() {
    assert_eq!(random(40).len(), 40);
    assert!(random(32).chars().all(|c| c.is_ascii_alphanumeric()));
    assert_ne!(random(32), random(32));
  }

  #[test]
  fn missing_keeps_existing_keys() {
    let existing = BTreeMap::from([("A".to_string(), ByteString(b"old".to_vec()))]);
    let add = missing(&existing, &[("A".into(), 32), ("B".into(), 16)]);
    assert_eq!(add.len(), 1);
    assert_eq!(add["B"].len(), 16);
  }

  #[test]
  fn unwanted_lists_removed_keys() {
    let existing = BTreeMap::from([
      ("A".to_string(), ByteString(b"1".to_vec())),
      ("B".to_string(), ByteString(b"2".to_vec())),
    ]);
    assert_eq!(unwanted(&existing, &[("A".into(), 8)]), vec!["B"]);
    assert!(unwanted(&existing, &[("A".into(), 8), ("B".into(), 8)]).is_empty());
  }

  #[test]
  fn token_compare() {
    assert!(token_matches("abc", "abc"));
    assert!(!token_matches("abc", "abd"));
    assert!(!token_matches("abc", "ab"));
    assert!(!token_matches("abc", ""));
    // tokens of different length compare in the same time, through fixed-size digests
    assert!(!token_matches(&"a".repeat(40), &"a".repeat(39)));
    assert!(token_matches(&"x".repeat(64), &"x".repeat(64)));
  }
}
