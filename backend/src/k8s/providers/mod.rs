//! Integrations of the provider kinds. Every provider variant turns the claim of an app into a
//! [`Contribution`]: objects to apply plus changes of the pod and the Ingress. Rendering is pure,
//! so every provider is tested without a cluster. A new provider is a new variant in `crd.rs`
//! plus a match arm in its category module.
use std::collections::BTreeMap;

use k8s_openapi::api::core::v1::{
  EnvFromSource, EnvVar, EnvVarSource, SecretEnvSource, SecretKeySelector, Volume, VolumeMount,
};
use kube::{ResourceExt, api::DynamicObject};
use serde_json::{Value, json};

use super::crd::App;

pub mod cert;
pub mod database;
pub mod dns;
pub mod ingress;
pub mod network;
pub mod oidc;
pub mod secret;
pub mod storage;

/// Why an app can not be rendered yet.
#[derive(Debug, PartialEq, Eq)]
pub enum PlanError {
  /// Waits for something that may appear later, e.g. a provider.
  Pending(String),
  /// The spec can not work as written.
  Invalid(String),
}

pub type PlanResult<T> = Result<T, PlanError>;

/// Extra configuration of the Ingress of a host.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct IngressExtras {
  pub annotations: BTreeMap<String, String>,
  pub tls_secret: Option<String>,
  /// Secret with a `ca.crt` clients must present a certificate of.
  pub client_ca_secret: Option<String>,
  /// Names of middlewares in the namespace of the app.
  pub middlewares: Vec<String>,
}

impl IngressExtras {
  pub fn merge(&mut self, other: IngressExtras) {
    self.annotations.extend(other.annotations);
    self.tls_secret = other.tls_secret.or(self.tls_secret.take());
    self.client_ca_secret = other.client_ca_secret.or(self.client_ca_secret.take());
    self.middlewares.extend(other.middlewares);
  }
}

/// When an object counts as ready.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadyWhen {
  /// A condition of this type has status `True`, or `status.phase` equals the type.
  Condition(&'static str),
  /// The field at the JSON pointer is `true`.
  FieldTrue(&'static str),
}

/// An object whose readiness decides the condition of an integration.
#[derive(Debug, Clone, PartialEq)]
pub struct Check {
  /// Condition type of the app the check belongs to.
  pub condition: &'static str,
  pub api_version: String,
  pub kind: String,
  pub namespace: Option<String>,
  pub name: String,
  pub ready: ReadyWhen,
}

impl Check {
  pub fn on(condition: &'static str, object: &DynamicObject, ready: ReadyWhen) -> Self {
    let types = object.types.clone().unwrap_or_default();
    Self {
      condition,
      api_version: types.api_version,
      kind: types.kind,
      namespace: object.namespace(),
      name: object.name_any(),
      ready,
    }
  }

  /// The message of the unmet ready condition, e.g. the error the controller of the object reports.
  pub fn problem(&self, status: &Value) -> Option<String> {
    let ReadyWhen::Condition(type_) = &self.ready else {
      return None;
    };
    status["conditions"]
      .as_array()?
      .iter()
      .find(|c| c["type"] == *type_ && c["status"] != "True")
      .and_then(|c| c["message"].as_str())
      .filter(|m| !m.is_empty())
      .map(String::from)
  }

  pub fn is_ready(&self, status: &Value) -> bool {
    match &self.ready {
      ReadyWhen::Condition(type_) => {
        let condition = status["conditions"]
          .as_array()
          .into_iter()
          .flatten()
          .any(|c| c["type"] == *type_ && c["status"] == "True");
        condition || status["phase"] == *type_
      }
      ReadyWhen::FieldTrue(pointer) => {
        json!({ "status": status }).pointer(pointer) == Some(&Value::Bool(true))
      }
    }
  }
}

/// What one integration adds to an app.
#[derive(Default, Debug, Clone)]
pub struct Contribution {
  /// Objects in the apps namespace, owned by the app.
  pub objects: Vec<DynamicObject>,
  pub env: Vec<EnvVar>,
  pub env_from: Vec<EnvFromSource>,
  pub volumes: Vec<Volume>,
  pub volume_mounts: Vec<VolumeMount>,
  /// Applies to the Ingress of every host.
  pub ingress: IngressExtras,
  pub checks: Vec<Check>,
}

impl Contribution {
  pub fn merge(&mut self, other: Contribution) {
    self.objects.extend(other.objects);
    self.env.extend(other.env);
    self.env_from.extend(other.env_from);
    self.volumes.extend(other.volumes);
    self.volume_mounts.extend(other.volume_mounts);
    self.ingress.merge(other.ingress);
    self.checks.extend(other.checks);
  }
}

/// Turns the claim of an app into a contribution. `self` is the spec of the provider.
pub trait Integration {
  type Claim;

  fn contribute(&self, app: &App, claim: &Self::Claim) -> PlanResult<Contribution>;
}

/// An object of any kind. Labels and owner are added when it is applied.
pub fn object(
  api_version: &str,
  kind: &str,
  namespace: Option<&str>,
  name: &str,
  body: Value,
) -> DynamicObject {
  let mut value = json!({
    "apiVersion": api_version,
    "kind": kind,
    "metadata": { "name": name },
  });
  if let Some(namespace) = namespace {
    value["metadata"]["namespace"] = namespace.into();
  }
  if let Value::Object(body) = body {
    for (key, field) in body {
      match (key.as_str(), field) {
        ("metadata", Value::Object(meta)) => {
          for (k, v) in meta {
            value["metadata"][k] = v;
          }
        }
        (_, field) => value[key] = field,
      }
    }
  }
  serde_json::from_value(value).expect("object is valid")
}

pub fn app_namespace(app: &App) -> String {
  app.namespace().unwrap_or_default()
}

/// A typed object in the namespace of the app, `name` replaces the name in its metadata.
pub fn owned_typed<K>(app: &App, name: &str, mut resource: K) -> DynamicObject
where
  K: kube::Resource<DynamicType = ()> + serde::Serialize,
{
  let meta = resource.meta_mut();
  meta.name = Some(name.into());
  meta.namespace = Some(app_namespace(app));
  serde_json::from_value(serde_json::to_value(&resource).expect("serializable"))
    .expect("a Kubernetes object")
}

/// An object in the namespace of the app.
pub fn owned(app: &App, api_version: &str, kind: &str, name: &str, body: Value) -> DynamicObject {
  object(api_version, kind, Some(&app_namespace(app)), name, body)
}

pub fn secret_env(name: &str, secret: &str, key: &str) -> EnvVar {
  EnvVar {
    name: name.into(),
    value_from: Some(EnvVarSource {
      secret_key_ref: Some(SecretKeySelector {
        name: secret.into(),
        key: key.into(),
        optional: None,
      }),
      ..Default::default()
    }),
    ..Default::default()
  }
}

pub fn secret_env_from(secret: &str, optional: bool) -> EnvFromSource {
  EnvFromSource {
    secret_ref: Some(SecretEnvSource {
      name: secret.into(),
      optional: optional.then_some(true),
    }),
    ..Default::default()
  }
}

/// Lowercase DNS label made of the input, for names derived from free text.
pub fn slug(input: &str) -> String {
  let mut out = String::new();
  for c in input.chars() {
    if c.is_ascii_alphanumeric() {
      out.push(c.to_ascii_lowercase());
    } else if !out.ends_with('-') {
      out.push('-');
    }
  }
  out.trim_matches('-').chars().take(63).collect()
}

/// Picks the provider of a claim: the named one or the default.
pub fn pick<'a, S>(
  category: &str,
  providers: &'a [(String, S)],
  name: Option<&str>,
  is_default: impl Fn(&S) -> bool,
) -> PlanResult<(&'a str, &'a S)> {
  let found = match name {
    Some(name) => providers.iter().find(|(n, _)| n == name),
    None => {
      let mut defaults = providers.iter().filter(|(_, spec)| is_default(spec));
      let first = defaults.next();
      if defaults.next().is_some() {
        return Err(PlanError::Invalid(format!(
          "more than one default {category} provider"
        )));
      }
      first
    }
  };
  match found {
    Some((name, spec)) => Ok((name, spec)),
    None => Err(PlanError::Pending(match name {
      Some(name) => format!("{category} provider {name} does not exist"),
      None => format!("no default {category} provider"),
    })),
  }
}

#[cfg(test)]
pub mod test {
  use super::*;
  use crate::k8s::crd::AppSpec;

  pub fn app(spec: Value) -> App {
    let spec: AppSpec = serde_json::from_value(spec).unwrap();
    let mut app = App::new("web", spec);
    app.metadata.namespace = Some("apps".into());
    app.metadata.uid = Some("uid-1".into());
    app
  }

  pub fn find<'a>(objects: &'a [DynamicObject], kind: &str, name: &str) -> &'a DynamicObject {
    objects
      .iter()
      .find(|o| o.types.as_ref().unwrap().kind == kind && o.name_any() == name)
      .unwrap_or_else(|| panic!("no {kind} {name} in {objects:#?}"))
  }

  #[test]
  fn object_keeps_body_and_metadata() {
    let obj = object(
      "v1",
      "ConfigMap",
      Some("ns"),
      "cm",
      json!({ "data": { "a": "b" } }),
    );
    assert_eq!(obj.namespace().as_deref(), Some("ns"));
    assert_eq!(obj.data["data"]["a"], "b");
    assert_eq!(obj.types.unwrap().kind, "ConfigMap");
  }

  #[test]
  fn slug_makes_dns_labels() {
    assert_eq!(slug("Grafana Admin"), "grafana-admin");
    assert_eq!(slug("--a__b--"), "a-b");
    assert_eq!(slug(&"x".repeat(100)).len(), 63);
  }

  #[test]
  fn pick_prefers_name_then_default() {
    let providers = vec![("a".to_string(), false), ("b".to_string(), true)];
    assert_eq!(pick("cert", &providers, Some("a"), |d| *d).unwrap().0, "a");
    assert_eq!(pick("cert", &providers, None, |d| *d).unwrap().0, "b");
    assert!(matches!(
      pick("cert", &providers, Some("c"), |d| *d),
      Err(PlanError::Pending(_))
    ));

    let two = vec![("a".to_string(), true), ("b".to_string(), true)];
    assert!(matches!(
      pick("cert", &two, None, |d| *d),
      Err(PlanError::Invalid(_))
    ));
    let none: Vec<(String, bool)> = vec![];
    assert!(matches!(
      pick("cert", &none, None, |d| *d),
      Err(PlanError::Pending(_))
    ));
  }

  #[test]
  fn checks_read_conditions_phase_and_fields() {
    let obj = object("x/v1", "Thing", Some("ns"), "t", json!({}));
    let check = Check::on("Thing", &obj, ReadyWhen::Condition("Ready"));
    assert!(check.is_ready(&json!({ "conditions": [{ "type": "Ready", "status": "True" }] })));
    assert!(!check.is_ready(&json!({ "conditions": [{ "type": "Ready", "status": "False" }] })));
    assert!(check.is_ready(&json!({ "phase": "Ready" })));
    assert!(!check.is_ready(&Value::Null));
    let failed =
      json!({ "conditions": [{ "type": "Ready", "status": "False", "message": "taken" }] });
    assert_eq!(check.problem(&failed).as_deref(), Some("taken"));
    assert_eq!(
      check
        .problem(&json!({ "conditions": [{ "type": "Ready", "status": "False", "message": "" }] })),
      None
    );
    assert_eq!(check.problem(&Value::Null), None);

    let field = Check::on("Thing", &obj, ReadyWhen::FieldTrue("/status/status"));
    assert!(field.is_ready(&json!({ "status": true })));
    assert!(!field.is_ready(&json!({ "status": false })));
  }

  #[test]
  fn extras_merge_keeps_existing_values() {
    let mut a = IngressExtras {
      tls_secret: Some("a".into()),
      middlewares: vec!["m1".into()],
      ..Default::default()
    };
    a.merge(IngressExtras {
      middlewares: vec!["m2".into()],
      ..Default::default()
    });
    assert_eq!(a.tls_secret.as_deref(), Some("a"));
    assert_eq!(a.middlewares, vec!["m1", "m2"]);
  }
}
