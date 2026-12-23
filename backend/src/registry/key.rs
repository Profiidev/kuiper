//! The key that signs registry tokens. It is not the login key: Kuiper's login check ignores the
//! audience, so a registry token signed with that key would log into Kuiper.
use std::collections::BTreeMap;

use centaurus::{
  db::{init::Connection, tables::ConnectionExt},
  error::Result,
};
use chrono::Utc;
use jsonwebtoken::EncodingKey;
use k8s_openapi::api::{apps::v1::Deployment, core::v1::ConfigMap};
use kube::{
  Api,
  api::{ObjectMeta, Patch, PatchParams},
};
use rand::rngs::SysRng;
use rsa::{
  PrivateKey, PublicKey,
  pkcs1::{DecodeRsaPrivateKey, EncodeRsaPrivateKey, EncodeRsaPublicKey},
  pkcs8::LineEnding,
};
use serde_json::json;
use tracing::info;
use uuid::Uuid;

use crate::{
  config::Config,
  k8s::{self, apply::MANAGER},
};

const KEY_NAME: &str = "registry";
/// ConfigMap with the public key, the registry mounts it.
pub const CONFIG_MAP: &str = "kuiper-registry-key";
pub const PUBLIC_KEY: &str = "public.pem";

/// Loads or creates the key and publishes its public half for the registry.
pub async fn init(config: &Config, db: &Connection) -> Result<EncodingKey> {
  let pem = match db.key().get_key_by_name(KEY_NAME.into()).await {
    Ok(key) => key.private_key,
    Err(_) => {
      info!("Generating the registry signing key");
      let bits = if cfg!(feature = "test") { 1024 } else { 2048 };
      let key = PrivateKey::new(&mut SysRng, bits)?
        .to_pkcs1_pem(LineEnding::LF)
        .map_err(std::io::Error::other)?
        .to_string();
      db.key()
        .create_key(KEY_NAME.into(), key.clone(), Uuid::new_v4())
        .await?;
      key
    }
  };
  let private = PrivateKey::from_pkcs1_pem(&pem).map_err(std::io::Error::other)?;
  let public = PublicKey::from(private)
    .to_pkcs1_pem(LineEnding::LF)
    .map_err(std::io::Error::other)?;

  if !config.registry_key_file.is_empty() {
    std::fs::write(&config.registry_key_file, &public)?;
  }
  if !config.pod_namespace.is_empty() && !config.k8s_disabled() {
    publish(config, &public).await?;
  }
  Ok(EncodingKey::from_rsa_pem(pem.as_bytes())?)
}

/// Writes the ConfigMap and restarts the registry if the key changed, it reads the key once.
async fn publish(config: &Config, public: &str) -> Result<()> {
  let client = k8s::client().await?;
  let api: Api<ConfigMap> = Api::namespaced(client.clone(), &config.pod_namespace);
  let old = api
    .get_opt(CONFIG_MAP)
    .await?
    .and_then(|c| c.data)
    .and_then(|d| d.get(PUBLIC_KEY).cloned());
  if old.as_deref() == Some(public) {
    return Ok(());
  }
  let map = ConfigMap {
    metadata: ObjectMeta {
      name: Some(CONFIG_MAP.into()),
      ..Default::default()
    },
    data: Some(BTreeMap::from([(PUBLIC_KEY.into(), public.into())])),
    ..Default::default()
  };
  api
    .patch(
      CONFIG_MAP,
      &PatchParams::apply(MANAGER).force(),
      &Patch::Apply(&map),
    )
    .await?;
  if old.is_some() {
    info!("Registry key changed, restarting the registry");
    let deployments: Api<Deployment> = Api::namespaced(client, &config.pod_namespace);
    let patch = json!({ "spec": { "template": { "metadata": { "annotations": {
      "kuiper.profidev.io/key-changed-at": Utc::now().to_rfc3339()
    } } } } });
    if let Err(e) = deployments
      .patch(
        &config.registry_deployment,
        &PatchParams::default(),
        &Patch::Merge(&patch),
      )
      .await
    {
      tracing::warn!("Failed to restart the registry: {e}");
    }
  }
  Ok(())
}
