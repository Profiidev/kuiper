//! Custom resources of Kuiper: one namespaced `App` and one cluster-scoped kind per provider
//! category. A provider holds exactly one typed variant, so switching e.g. the certificate
//! backend of all apps means editing one provider.
use std::collections::BTreeMap;

use k8s_openapi::{
  api::core::v1::ResourceRequirements,
  apiextensions_apiserver::pkg::apis::apiextensions::v1::CustomResourceDefinition,
  apimachinery::pkg::apis::meta::v1::Condition,
};
use kube::{CustomResource, CustomResourceExt};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

pub const GROUP: &str = "kuiper.profidev.io";
pub const VERSION: &str = "v1alpha1";

/// A container that runs in the namespace of the resource and is optionally exposed via HTTPS.
#[derive(CustomResource, Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
#[kube(
  group = "kuiper.profidev.io",
  version = "v1alpha1",
  kind = "App",
  plural = "apps",
  namespaced,
  status = "AppStatus",
  printcolumn = r#"{"name":"Image","type":"string","jsonPath":".spec.image"}"#,
  printcolumn = r#"{"name":"Ready","type":"string","jsonPath":".status.conditions[?(@.type==\"Ready\")].status"}"#,
  printcolumn = r#"{"name":"Reason","type":"string","jsonPath":".status.conditions[?(@.type==\"Ready\")].reason"}"#,
  printcolumn = r#"{"name":"Age","type":"date","jsonPath":".metadata.creationTimestamp"}"#
)]
#[serde(rename_all = "camelCase")]
pub struct AppSpec {
  /// Image reference, e.g. `ghcr.io/org/app:latest`. A tag is pinned to its digest on deploy.
  #[schemars(length(min = 1))]
  pub image: String,
  #[serde(default = "one")]
  #[schemars(range(min = 0))]
  pub replicas: i32,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub command: Option<Vec<String>>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub args: Option<Vec<String>>,
  /// Plain environment variables, stored in a ConfigMap.
  #[serde(default)]
  pub env: BTreeMap<String, String>,
  #[serde(default)]
  #[schemars(extend("x-kubernetes-list-type" = "map", "x-kubernetes-list-map-keys" = ["name"]))]
  pub ports: Vec<Port>,
  /// Hostnames the app is exposed on via the ingress provider.
  #[serde(default)]
  #[schemars(extend("x-kubernetes-list-type" = "map", "x-kubernetes-list-map-keys" = ["host"]))]
  pub hosts: Vec<Host>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub resources: Option<ResourceRequirements>,
  #[serde(default)]
  pub probes: Probes,
  #[serde(default)]
  #[schemars(extend("x-kubernetes-list-type" = "map", "x-kubernetes-list-map-keys" = ["name"]))]
  pub volumes: Vec<Volume>,
  /// Config files, stored in a ConfigMap.
  #[serde(default)]
  pub files: Vec<File>,
  #[serde(default)]
  pub secrets: Secrets,
  /// Secrets of type `kubernetes.io/dockerconfigjson` in the namespace of the app.
  #[serde(default)]
  pub image_pull_secrets: Vec<String>,
  /// Name of the ingress provider: the default one if omitted. Null exposes no host.
  #[serde(
    default,
    deserialize_with = "present",
    skip_serializing_if = "Option::is_none"
  )]
  pub ingress: Option<Option<String>>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub database: Option<DatabaseClaim>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub storage: Option<StorageClaim>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub oidc: Option<OidcClaim>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub network: Option<NetworkClaim>,
  /// Users and groups of Kuiper that can see and edit the app in the UI.
  #[serde(default)]
  pub access: Access,
}

fn one() -> i32 {
  1
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct Port {
  #[schemars(regex(pattern = r"^[a-z]([-a-z0-9]{0,13}[a-z0-9])?$"))]
  pub name: String,
  #[schemars(range(min = 1, max = 65535))]
  pub port: i32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Host {
  #[schemars(regex(
    pattern = r"^[a-z0-9]([-a-z0-9]*[a-z0-9])?(\.[a-z0-9]([-a-z0-9]*[a-z0-9])?)+$"
  ))]
  pub host: String,
  /// Defaults to `/` on the first port.
  #[serde(default)]
  pub paths: Vec<HostPath>,
  /// Name of the cert provider: the default one if omitted, none if null.
  #[serde(
    default,
    deserialize_with = "present",
    skip_serializing_if = "Option::is_none"
  )]
  pub cert: Option<Option<String>>,
  /// Name of the DNS provider: the default one if omitted, none if null.
  #[serde(
    default,
    deserialize_with = "present",
    skip_serializing_if = "Option::is_none"
  )]
  pub dns: Option<Option<String>>,
  /// Overrides the proxy setting of the DNS provider, if it supports one.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub proxied: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct HostPath {
  #[serde(default = "root")]
  #[schemars(regex(pattern = r"^/"))]
  pub path: String,
  /// Name of the port, the first port if omitted.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub port: Option<String>,
}

/// Keeps an explicit `null` apart from a missing field.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
  T::deserialize(d).map(Some)
}

fn root() -> String {
  "/".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
pub struct Probes {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub liveness: Option<HttpProbe>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub readiness: Option<HttpProbe>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct HttpProbe {
  #[schemars(regex(pattern = r"^/"))]
  pub path: String,
  /// Name of the port, the first port if omitted.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub port: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Volume {
  #[schemars(regex(pattern = r"^[a-z0-9]([-a-z0-9]*[a-z0-9])?$"))]
  pub name: String,
  #[schemars(regex(pattern = r"^/"))]
  pub mount_path: String,
  /// Requested size, e.g. `1Gi`.
  pub size: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub storage_class: Option<String>,
  #[serde(default = "rwo")]
  pub access_mode: String,
}

fn rwo() -> String {
  "ReadWriteOnce".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct File {
  #[schemars(regex(pattern = r"^/"))]
  pub path: String,
  pub content: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
pub struct Secrets {
  /// Random values created once and never changed, e.g. for `SECRET_KEY_BASE`.
  #[serde(default)]
  pub generate: Vec<GeneratedSecret>,
  /// Secrets synced from a secret provider into the environment.
  #[serde(default)]
  pub external: Vec<ExternalSecretRef>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct GeneratedSecret {
  #[schemars(regex(pattern = r"^[-._a-zA-Z0-9]+$"))]
  pub key: String,
  #[serde(default = "secret_length")]
  #[schemars(range(min = 16, max = 256))]
  pub length: usize,
}

pub fn secret_length() -> usize {
  32
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct ExternalSecretRef {
  /// Name of the secret provider, the default one if omitted.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub provider: Option<String>,
  /// Key of the secret in the provider, e.g. `apps/sure`.
  pub key: String,
  /// Properties to sync, all if empty.
  #[serde(default)]
  pub properties: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
pub struct DatabaseClaim {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub provider: Option<String>,
  /// Environment variables built from templates of the provider, the provider's
  /// defaults if empty.
  #[serde(default)]
  pub env: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
pub struct StorageClaim {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub provider: Option<String>,
  /// Overrides the names of the injected keys, by provider field.
  #[serde(default)]
  pub keys: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OidcClaim {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub provider: Option<String>,
  /// Groups that may log in.
  #[serde(default)]
  pub groups: Vec<String>,
  /// Emails of users that may log in, in addition to the groups.
  #[serde(default)]
  pub users: Vec<String>,
  /// Callback path of the app's own OIDC login, e.g. `/auth/callback`.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub redirect_path: Option<String>,
  /// Protects all hosts with a login in front of the app.
  #[serde(default)]
  pub forward_auth: bool,
  #[serde(default = "client_id_key")]
  pub client_id_key: String,
  #[serde(default = "client_secret_key")]
  pub client_secret_key: String,
}

fn client_id_key() -> String {
  "OIDC_CLIENT_ID".into()
}

fn client_secret_key() -> String {
  "OIDC_CLIENT_SECRET".into()
}

impl Default for OidcClaim {
  fn default() -> Self {
    Self {
      provider: None,
      groups: Vec::new(),
      users: Vec::new(),
      redirect_path: None,
      forward_auth: false,
      client_id_key: client_id_key(),
      client_secret_key: client_secret_key(),
    }
  }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NetworkClaim {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub provider: Option<String>,
  /// TCP ports the app may reach on the internet, in addition to the provider's.
  #[serde(default)]
  pub egress_ports: Vec<u16>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
pub struct Access {
  #[serde(default)]
  pub users: Vec<Uuid>,
  #[serde(default)]
  pub groups: Vec<Uuid>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub observed_generation: Option<i64>,
  #[serde(default)]
  pub conditions: Vec<Condition>,
  /// Image the digest was resolved for.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub image: Option<String>,
  /// Written as null when unset: the status is merge patched, an omitted digest would stay.
  #[serde(default)]
  pub digest: Option<String>,
  /// Last handled redeploy request.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub redeploy_at: Option<String>,
  /// Latest deploys first.
  #[serde(default)]
  pub history: Vec<Deploy>,
  /// URLs the app is reachable at.
  #[serde(default)]
  pub urls: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Deploy {
  pub image: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub digest: Option<String>,
  /// RFC 3339 time of the deploy.
  pub at: String,
  pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub observed_generation: Option<i64>,
  #[serde(default)]
  pub conditions: Vec<Condition>,
}

/// Declares a cluster-scoped provider kind whose spec holds `default` and exactly one variant.
macro_rules! provider {
  ($(#[$doc:meta])* $kind_lit:literal, $spec:ident, $plural:literal, { $($(#[$fdoc:meta])* $field:ident: $ty:ty => $json:literal),+ $(,)? }) => {
    $(#[$doc])*
    #[derive(CustomResource, Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
    #[kube(
      group = "kuiper.profidev.io",
      version = "v1alpha1",
      kind = $kind_lit,
      plural = $plural,
      status = "ProviderStatus",
      validation = Rule::new(concat!("[", $("has(self.spec.", $json, "),",)+ "].filter(x, x).size() == 1"))
        .message("exactly one provider type must be set"),
      printcolumn = r#"{"name":"Default","type":"boolean","jsonPath":".spec.default"}"#,
      printcolumn = r#"{"name":"Ready","type":"string","jsonPath":".status.conditions[?(@.type==\"Ready\")].status"}"#,
      printcolumn = r#"{"name":"Reason","type":"string","jsonPath":".status.conditions[?(@.type==\"Ready\")].reason"}"#
    )]
    #[serde(rename_all = "camelCase")]
    pub struct $spec {
      /// Used by apps that name no provider of this kind. Only one may be the default.
      #[serde(default)]
      pub default: bool,
      $(
        $(#[$fdoc])*
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub $field: Option<$ty>,
      )+
    }

    impl $spec {
      /// Name of the variant that is set.
      pub fn variant(&self) -> &'static str {
        $(if self.$field.is_some() { return $json; })+
        "none"
      }
    }
  };
}

provider!(
  /// Renders the Ingress objects of apps.
  "IngressProvider", IngressProviderSpec, "ingressproviders", {
    traefik: Traefik => "traefik",
  }
);

provider!(
  /// Provides the TLS certificate of app hosts.
  "CertProvider", CertProviderSpec, "certproviders", {
    cert_manager: CertManager => "certManager",
    existing_secret: ExistingSecret => "existingSecret",
  }
);

provider!(
  /// Publishes DNS records of app hosts.
  "DnsProvider", DnsProviderSpec, "dnsproviders", {
    external_dns: ExternalDns => "externalDns",
  }
);

provider!(
  /// Creates a database per app.
  "DatabaseProvider", DatabaseProviderSpec, "databaseproviders", {
    db_operator: DbOperator => "dbOperator",
  }
);

provider!(
  /// Creates an S3 bucket and key per app.
  "StorageProvider", StorageProviderSpec, "storageproviders", {
    garage: Garage => "garage",
  }
);

provider!(
  /// Syncs secrets from an external store.
  "SecretProvider", SecretProviderSpec, "secretproviders", {
    external_secrets: ExternalSecrets => "externalSecrets",
  }
);

provider!(
  /// Creates an OIDC client per app.
  "OidcProvider", OidcProviderSpec, "oidcproviders", {
    positron: Positron => "positron",
  }
);

provider!(
  /// Restricts the egress of apps.
  "NetworkPolicyProvider", NetworkPolicyProviderSpec, "networkpolicyproviders", {
    cilium: Cilium => "cilium",
  }
);

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Traefik {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ingress_class: Option<String>,
  /// Router entrypoints, e.g. `websecure`. Traefik's defaults if empty.
  #[serde(default)]
  pub entrypoints: Vec<String>,
  /// Extra annotations of every Ingress.
  #[serde(default)]
  pub annotations: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CertManager {
  pub issuer: String,
  #[serde(default = "cluster_issuer")]
  pub issuer_kind: String,
}

fn cluster_issuer() -> String {
  "ClusterIssuer".into()
}

/// A TLS secret that already exists in the apps namespace, e.g. a Cloudflare origin certificate
/// distributed with a ClusterExternalSecret.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExistingSecret {
  pub secret_name: String,
  /// Secret with a `ca.crt` that clients must present a certificate of, e.g. Cloudflare's
  /// authenticated origin pull CA. Also exists in the apps namespace.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub client_auth_ca_secret: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalDns {
  /// Record target, e.g. `cluster.profidev.io`.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub target: Option<String>,
  /// Default of `cloudflare-proxied`, unset if omitted. Apps can only choose the proxy setting of
  /// a host when this is set.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub cloudflare_proxied: Option<bool>,
  /// Only publish the hostnames of the annotation, not the rules of the Ingress.
  #[serde(default = "yes")]
  pub annotation_only: bool,
}

fn yes() -> bool {
  true
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
pub struct DbOperator {
  /// Name of the DbInstance.
  pub instance: String,
  /// Default environment variable templates, `DATABASE_URL` for postgres if empty.
  #[serde(default)]
  pub env: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Garage {
  /// Name of the GarageCluster.
  pub cluster: String,
  /// Namespace of the GarageCluster. It needs a GarageReferenceGrant that lets GarageBuckets
  /// and GarageKeys of the apps namespace use the cluster.
  pub cluster_namespace: String,
  /// Overrides of the GarageKey `secretTemplate` key names.
  #[serde(default)]
  pub keys: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExternalSecrets {
  pub store: String,
  #[serde(default = "cluster_secret_store")]
  pub store_kind: String,
  #[serde(default = "refresh_interval")]
  pub refresh_interval: String,
}

fn cluster_secret_store() -> String {
  "ClusterSecretStore".into()
}

fn refresh_interval() -> String {
  "5m".into()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Positron {
  /// Issuer of positron, e.g. `https://profidev.io/api/oauth`. Used by forward auth.
  pub issuer_url: String,
  #[serde(default = "oidc_plugin")]
  pub middleware_plugin: String,
  #[serde(default = "oidc_scopes")]
  pub scopes: Vec<String>,
}

fn oidc_plugin() -> String {
  "traefik-oidc-auth".into()
}

fn oidc_scopes() -> Vec<String> {
  vec!["openid".into(), "profile".into(), "email".into()]
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cilium {
  /// TCP ports every app may reach on the internet.
  #[serde(default)]
  pub egress_ports: Vec<u16>,
}

pub fn all() -> Vec<CustomResourceDefinition> {
  vec![
    App::crd(),
    IngressProvider::crd(),
    CertProvider::crd(),
    DnsProvider::crd(),
    DatabaseProvider::crd(),
    StorageProvider::crd(),
    SecretProvider::crd(),
    OidcProvider::crd(),
    NetworkPolicyProvider::crd(),
  ]
}

#[cfg(test)]
mod test {
  use super::*;

  #[test]
  fn generated_secrets_are_at_least_16_long() {
    let crd = serde_json::to_value(App::crd()).unwrap();
    let length = crd.pointer(
      "/spec/versions/0/schema/openAPIV3Schema/properties/spec/properties/secrets/properties/generate/items/properties/length",
    );
    assert_eq!(
      length.and_then(|l| l["minimum"].as_f64()),
      Some(16.0),
      "{length:?}"
    );
  }

  #[test]
  fn crds_generate_and_serialize() {
    let crds = all();
    assert_eq!(crds.len(), 9);
    for crd in crds {
      assert_eq!(crd.spec.group, GROUP);
      serde_saphyr::to_string(&crd).unwrap();
    }
  }

  #[test]
  fn providers_are_cluster_scoped_and_app_namespaced() {
    assert_eq!(App::crd().spec.scope, "Namespaced");
    assert_eq!(CertProvider::crd().spec.scope, "Cluster");
  }

  #[test]
  fn provider_validation_lists_all_variants() {
    let crd = serde_json::to_value(CertProvider::crd()).unwrap();
    let rule = crd["spec"]["versions"][0]["schema"]["openAPIV3Schema"]["x-kubernetes-validations"]
      [0]["rule"]
      .as_str()
      .unwrap()
      .to_string();
    assert!(rule.contains("has(self.spec.certManager)"), "{rule}");
    assert!(rule.contains("has(self.spec.existingSecret)"), "{rule}");
  }

  #[test]
  fn unset_digest_clears_the_patched_status() {
    let status = serde_json::to_value(AppStatus::default()).unwrap();
    assert_eq!(status["digest"], serde_json::Value::Null);
    assert!(status.as_object().unwrap().contains_key("digest"));
  }

  #[test]
  fn spec_defaults_apply() {
    let spec: AppSpec = serde_json::from_value(serde_json::json!({
      "image": "nginx",
      "hosts": [{ "host": "a.example.com", "paths": [{}] }],
      "volumes": [{ "name": "data", "mountPath": "/data", "size": "1Gi" }],
      "oidc": {}
    }))
    .unwrap();
    assert_eq!(spec.replicas, 1);
    assert_eq!(spec.hosts[0].paths[0].path, "/");
    assert_eq!(spec.volumes[0].access_mode, "ReadWriteOnce");
    assert_eq!(spec.oidc.unwrap().client_id_key, "OIDC_CLIENT_ID");
  }

  #[test]
  fn variant_names_match_fields() {
    let spec = CertProviderSpec {
      existing_secret: Some(ExistingSecret {
        secret_name: "tls".into(),
        client_auth_ca_secret: None,
      }),
      ..Default::default()
    };
    assert_eq!(spec.variant(), "existingSecret");
    assert_eq!(CertProviderSpec::default().variant(), "none");
  }
}
