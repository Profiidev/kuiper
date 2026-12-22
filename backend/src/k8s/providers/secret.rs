//! Secrets synced from an external store.
use kube::ResourceExt;
use serde_json::json;

use super::{Check, Contribution, Integration, PlanResult, ReadyWhen, owned, secret_env_from};
use crate::k8s::crd::{App, ExternalSecretRef, SecretProviderSpec};

pub const CONDITION: &str = "Secrets";

/// One external secret of an app and its position in the spec, which names the objects.
pub struct SecretClaim {
  pub index: usize,
  pub secret: ExternalSecretRef,
}

impl Integration for SecretProviderSpec {
  type Claim = SecretClaim;

  fn contribute(&self, app: &App, claim: &SecretClaim) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    if let Some(eso) = &self.external_secrets {
      let name = format!("{}-ext-{}", app.name_any(), claim.index);
      let key = &claim.secret.key;
      let mut spec = json!({
        "refreshInterval": eso.refresh_interval,
        "secretStoreRef": { "name": eso.store, "kind": eso.store_kind },
        "target": { "name": name },
      });
      if claim.secret.properties.is_empty() {
        spec["dataFrom"] = json!([{ "extract": { "key": key } }]);
      } else {
        spec["data"] = claim
          .secret
          .properties
          .iter()
          .map(|p| json!({ "secretKey": p, "remoteRef": { "key": key, "property": p } }))
          .collect();
      }
      let object = owned(
        app,
        "external-secrets.io/v1",
        "ExternalSecret",
        &name,
        json!({ "spec": spec }),
      );
      out
        .checks
        .push(Check::on(CONDITION, &object, ReadyWhen::Condition("Ready")));
      out.objects.push(object);
      out.env_from.push(secret_env_from(&name, false));
    }
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use super::*;
  use crate::k8s::{
    crd::ExternalSecrets,
    providers::test::{app, find},
  };

  fn spec() -> SecretProviderSpec {
    SecretProviderSpec {
      external_secrets: Some(ExternalSecrets {
        store: "vault".into(),
        store_kind: "ClusterSecretStore".into(),
        refresh_interval: "5m".into(),
      }),
      ..Default::default()
    }
  }

  #[test]
  fn external_secrets_extracts_whole_key() {
    let secret = ExternalSecretRef {
      provider: None,
      key: "apps/sure".into(),
      properties: vec![],
    };
    let out = spec()
      .contribute(
        &app(json!({ "image": "nginx" })),
        &SecretClaim { index: 0, secret },
      )
      .unwrap();
    let es = find(&out.objects, "ExternalSecret", "web-ext-0");
    assert_eq!(
      es.data["spec"]["dataFrom"][0]["extract"]["key"],
      "apps/sure"
    );
    assert_eq!(es.data["spec"]["secretStoreRef"]["name"], "vault");
    assert_eq!(es.data["spec"]["target"]["name"], "web-ext-0");
    assert_eq!(
      out.env_from[0].secret_ref.as_ref().unwrap().name,
      "web-ext-0"
    );
  }

  #[test]
  fn external_secrets_maps_properties() {
    let secret = ExternalSecretRef {
      provider: None,
      key: "apps/x".into(),
      properties: vec!["A".into(), "B".into()],
    };
    let out = spec()
      .contribute(
        &app(json!({ "image": "nginx" })),
        &SecretClaim { index: 2, secret },
      )
      .unwrap();
    let es = find(&out.objects, "ExternalSecret", "web-ext-2");
    assert!(es.data["spec"].get("dataFrom").is_none());
    assert_eq!(es.data["spec"]["data"][1]["remoteRef"]["property"], "B");
    assert_eq!(es.data["spec"]["data"][1]["secretKey"], "B");
  }
}
