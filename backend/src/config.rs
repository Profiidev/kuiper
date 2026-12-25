use aide::OperationIo;
use axum::{Extension, extract::FromRequestParts};
use centaurus::{
  Config,
  backend::{
    auth::settings::{AuthConfig, UserSettings},
    config::{BaseConfig, MetricsConfig, SiteConfig},
  },
  db::config::DBConfig,
  mail::MailSettings,
};
use figment::{
  Figment,
  providers::{Env, Serialized},
};
use serde::{Deserialize, Serialize};
use tracing::instrument;

#[derive(Deserialize, Serialize, Clone, FromRequestParts, Config, OperationIo)]
#[from_request(via(Extension))]
pub struct Config {
  #[base]
  #[serde(flatten)]
  pub base: BaseConfig,
  #[serde(flatten)]
  pub db: DBConfig,
  #[metrics]
  #[serde(flatten)]
  pub metrics: MetricsConfig,
  #[site]
  #[serde(flatten)]
  pub site: SiteConfig,
  #[auth]
  #[serde(flatten)]
  pub auth: AuthConfig,
  #[mail]
  #[serde(flatten)]
  pub mail: MailSettings,
  #[oidc]
  #[serde(flatten)]
  pub oidc: UserSettings,

  pub db_url: String,
  pub admin_group: String,

  /// Test builds only: run without a cluster, the app API answers 503.
  #[cfg(feature = "test")]
  pub k8s_disabled: bool,
  /// Comma-separated registries reached via plain HTTP, e.g. `registry.local:5000`.
  pub insecure_registries: String,
  /// The namespace of all apps. Kuiper needs rights only there.
  pub apps_namespace: String,
  /// Namespace of the Kuiper pod, it holds the ConfigMap with the registry key.
  pub pod_namespace: String,

  /// Host of the built-in registry as image names use it, e.g. `registry.example.com`.
  /// Empty turns the registry off.
  pub registry_host: String,
  /// How Kuiper itself reaches the registry, e.g. `http://kuiper-registry.kuiper.svc:5000`.
  pub registry_url: String,
  /// The `service` and token audience the registry is configured with.
  pub registry_service: String,
  /// The last deploys of an app whose images the cleanup keeps.
  pub registry_keep_deploys: usize,
  /// Images deployed or pushed within this many days are kept.
  pub registry_keep_days: i64,
  /// Repositories a user without admin rights may reserve for apps that do not exist yet.
  pub registry_max_reservations: u64,
  /// Writes the public key of the registry tokens to this file, for setups without a ConfigMap.
  pub registry_key_file: String,
  /// The Deployment of the registry, restarted when the key changes.
  pub registry_deployment: String,

  /// Days the access tokens of a `kuiper login` in the browser work.
  pub cli_token_days: u32,
}

impl Config {
  /// Whether to run without Kubernetes; only test builds can.
  pub fn k8s_disabled(&self) -> bool {
    #[cfg(feature = "test")]
    return self.k8s_disabled;
    #[cfg(not(feature = "test"))]
    false
  }
}

impl Default for Config {
  fn default() -> Self {
    Self {
      base: BaseConfig::default(),
      db: DBConfig::default(),
      site: SiteConfig::default(),
      mail: MailSettings::default(),
      oidc: UserSettings::default(),
      db_url: "".to_string(),
      admin_group: "Admin".to_string(),
      #[cfg(feature = "test")]
      k8s_disabled: false,
      insecure_registries: String::new(),
      apps_namespace: "kuiper-apps".to_string(),
      pod_namespace: String::new(),
      registry_host: String::new(),
      registry_url: String::new(),
      registry_service: "kuiper-registry".to_string(),
      registry_keep_deploys: 3,
      registry_keep_days: 3,
      registry_max_reservations: 10,
      registry_key_file: String::new(),
      registry_deployment: "kuiper-registry".to_string(),
      cli_token_days: 30,
      metrics: MetricsConfig {
        metrics_name: "kuiper".to_string(),
        ..Default::default()
      },
      auth: AuthConfig {
        auth_pepper: "__kuiper_PEPPER__".to_string(),
        auth_jwt_expiration: 60 * 60 * 24, // 1 days
        ..Default::default()
      },
    }
  }
}

impl Config {
  pub fn insecure_registries(&self) -> Vec<String> {
    self
      .insecure_registries
      .split(',')
      .map(str::trim)
      .filter(|r| !r.is_empty())
      .map(Into::into)
      .collect()
  }

  #[instrument]
  pub fn parse() -> Self {
    let config = Figment::new()
      .merge(Serialized::defaults(Self::default()))
      .merge(Env::raw().global());

    let mut config: Self = config.extract().expect("Failed to parse configuration");

    if config.db_url.is_empty() {
      panic!("Database URL is not set");
    }

    if config.db_url.starts_with("sqlite") {
      config.db.validate_sqlite();
    }

    if let Err(e) = config.validate_namespaces() {
      panic!("{e}");
    }

    config
  }

  /// Apps must get a namespace of their own: Kuiper force-applies and prunes everything there,
  /// so sharing it with Kuiper itself or the cluster would hand those workloads to the apps.
  pub fn validate_namespaces(&self) -> Result<(), String> {
    const RESERVED: [&str; 4] = ["default", "kube-system", "kube-public", "kube-node-lease"];
    let apps = self.apps_namespace.trim();
    if apps.is_empty() {
      return Err("APPS_NAMESPACE must not be empty".into());
    }
    if apps == self.pod_namespace.trim() {
      return Err(format!(
        "APPS_NAMESPACE must differ from the namespace of Kuiper itself ({apps})"
      ));
    }
    if RESERVED.contains(&apps) {
      return Err(format!(
        "APPS_NAMESPACE must not be the system namespace {apps}"
      ));
    }
    Ok(())
  }
}

#[cfg(test)]
mod test {
  use super::*;

  fn config(apps: &str, pod: &str) -> Config {
    Config {
      apps_namespace: apps.into(),
      pod_namespace: pod.into(),
      ..Default::default()
    }
  }

  #[test]
  fn apps_namespace_must_be_its_own() {
    assert!(
      config("kuiper-apps", "kuiper")
        .validate_namespaces()
        .is_ok()
    );
    assert!(config("kuiper-apps", "").validate_namespaces().is_ok());
    assert!(config("", "kuiper").validate_namespaces().is_err());
    assert!(config("  ", "kuiper").validate_namespaces().is_err());
    assert!(config("kuiper", "kuiper").validate_namespaces().is_err());
    for reserved in ["default", "kube-system", "kube-public", "kube-node-lease"] {
      assert!(config(reserved, "kuiper").validate_namespaces().is_err());
    }
  }
}
