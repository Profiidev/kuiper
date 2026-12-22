//! Resolves image tags to digests, so a redeploy only rolls the pods when the image changed.
use base64::{Engine, prelude::BASE64_STANDARD};
use centaurus::{bail, error::Result};
use k8s_openapi::api::core::v1::Secret;
use kube::{Api, Client};
use oci_client::{
  Reference,
  client::{ClientConfig, ClientProtocol},
  secrets::RegistryAuth,
};
use serde_json::Value;

/// The digest of an image that is already pinned.
pub fn digest_of(image: &str) -> Option<&str> {
  image.split_once('@').map(|(_, digest)| digest)
}

/// The image pinned to the digest, keeping the tag for readers.
pub fn pinned(image: &str, digest: &str) -> String {
  let base = image.split_once('@').map_or(image, |(base, _)| base);
  format!("{base}@{digest}")
}

/// Docker Hub has several names, the registry of a [`Reference`] is `index.docker.io`.
fn normalize(host: &str) -> &str {
  let host = host
    .trim_start_matches("https://")
    .trim_start_matches("http://");
  let host = host.split('/').next().unwrap_or(host);
  match host {
    "docker.io" | "registry-1.docker.io" | "index.docker.io" => "index.docker.io",
    host => host,
  }
}

/// Credentials for the registry from `.dockerconfigjson` contents.
pub fn auth_for(registry: &str, configs: &[Value]) -> RegistryAuth {
  let registry = normalize(registry);
  for config in configs {
    let Some(auths) = config["auths"].as_object() else {
      continue;
    };
    for (host, entry) in auths {
      if normalize(host) != registry {
        continue;
      }
      if let (Some(user), Some(password)) = (entry["username"].as_str(), entry["password"].as_str())
      {
        return RegistryAuth::Basic(user.into(), password.into());
      }
      let decoded = entry["auth"]
        .as_str()
        .and_then(|auth| BASE64_STANDARD.decode(auth).ok())
        .and_then(|auth| String::from_utf8(auth).ok());
      if let Some((user, password)) = decoded.as_deref().and_then(|a| a.split_once(':')) {
        return RegistryAuth::Basic(user.into(), password.into());
      }
    }
  }
  RegistryAuth::Anonymous
}

/// Docker config contents of the pull secrets that exist.
async fn docker_configs(client: &Client, namespace: &str, secrets: &[String]) -> Vec<Value> {
  let api: Api<Secret> = Api::namespaced(client.clone(), namespace);
  let mut configs = Vec::new();
  for name in secrets {
    let Ok(Some(secret)) = api.get_opt(name).await else {
      continue;
    };
    let data = secret.data.unwrap_or_default();
    if let Some(config) = data
      .get(".dockerconfigjson")
      .and_then(|c| serde_json::from_slice(&c.0).ok())
    {
      configs.push(config);
    }
  }
  configs
}

/// Digest of the image in its registry. `insecure` registries are reached via plain HTTP.
pub async fn resolve(
  client: &Client,
  namespace: &str,
  image: &str,
  pull_secrets: &[String],
  insecure: &[String],
) -> Result<String> {
  if let Some(digest) = digest_of(image) {
    return Ok(digest.into());
  }
  let reference: Reference = match image.parse() {
    Ok(reference) => reference,
    Err(e) => {
      bail!(BAD_REQUEST, format!("invalid image {image}: {e}"));
    }
  };
  let configs = docker_configs(client, namespace, pull_secrets).await;
  let auth = auth_for(reference.resolve_registry(), &configs);
  let registry = oci_client::Client::new(ClientConfig {
    protocol: ClientProtocol::HttpsExcept(insecure.to_vec()),
    ..Default::default()
  });
  match registry.fetch_manifest_digest(&reference, &auth).await {
    Ok(digest) => Ok(digest),
    Err(e) => {
      bail!(BAD_GATEWAY, format!("failed to resolve {image}: {e}"));
    }
  }
}

#[cfg(test)]
mod test {
  use serde_json::json;

  use super::*;

  #[test]
  fn pinning_keeps_tag_and_replaces_digest() {
    assert_eq!(pinned("nginx:1", "sha256:a"), "nginx:1@sha256:a");
    assert_eq!(pinned("nginx:1@sha256:a", "sha256:b"), "nginx:1@sha256:b");
    assert_eq!(digest_of("nginx@sha256:a"), Some("sha256:a"));
    assert_eq!(digest_of("localhost:5000/nginx:1"), None);
  }

  #[test]
  fn auth_reads_auth_field_and_user_password() {
    let configs = vec![
      json!({ "auths": { "https://index.docker.io/v1/": { "auth": BASE64_STANDARD.encode("hub:pw") } } }),
      json!({ "auths": { "ghcr.io": { "username": "me", "password": "token" } } }),
    ];
    let RegistryAuth::Basic(user, password) = auth_for("index.docker.io", &configs) else {
      panic!("no docker hub auth");
    };
    assert_eq!((user.as_str(), password.as_str()), ("hub", "pw"));
    let RegistryAuth::Basic(user, _) = auth_for("ghcr.io", &configs) else {
      panic!("no ghcr auth");
    };
    assert_eq!(user, "me");
    assert!(matches!(
      auth_for("quay.io", &configs),
      RegistryAuth::Anonymous
    ));
  }

  #[test]
  fn docker_hub_names_match() {
    let configs = vec![json!({ "auths": { "docker.io": { "username": "a", "password": "b" } } })];
    assert!(matches!(
      auth_for("index.docker.io", &configs),
      RegistryAuth::Basic(..)
    ));
    assert!(matches!(
      auth_for("registry.example.com", &[json!({})]),
      RegistryAuth::Anonymous
    ));
  }
}
