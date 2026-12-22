//! An S3 bucket and key per app.
use kube::ResourceExt;
use serde_json::{Map, Value, json};

use super::{
  Check, Contribution, Integration, PlanResult, ReadyWhen, app_namespace, owned, secret_env_from,
};
use crate::k8s::crd::{App, StorageClaim, StorageProviderSpec};

pub const CONDITION: &str = "Storage";

const GARAGE: &str = "garage.rajsingh.info/v1beta1";

/// Key names of the GarageKey secret, matching the `S3_*` names the apps used from Vault.
fn garage_keys() -> Map<String, Value> {
  let Value::Object(map) = json!({
    "accessKeyIdKey": "S3_ACCESS_KEY",
    "secretAccessKeyKey": "S3_SECRET_KEY",
    "regionKey": "S3_REGION",
    "endpointKey": "S3_HOST",
    "hostKey": "S3_HOST_PORT",
    "schemeKey": "S3_SCHEME",
    "bucketNameKey": "S3_BUCKET",
  }) else {
    unreachable!()
  };
  map
}

impl Integration for StorageProviderSpec {
  type Claim = StorageClaim;

  fn contribute(&self, app: &App, claim: &StorageClaim) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    if let Some(garage) = &self.garage {
      let ns = app_namespace(app);
      let name = app.name_any();
      // bucket aliases are global in Garage, the namespace keeps them apart between installs
      let alias = format!("{ns}-{name}");
      let secret = format!("{name}-s3");
      let cluster = json!({ "name": garage.cluster, "namespace": garage.cluster_namespace });

      let bucket = owned(
        app,
        GARAGE,
        "GarageBucket",
        &name,
        json!({ "spec": {
          "clusterRef": cluster,
          "globalAlias": alias,
          "deletionPolicy": "Delete",
        }}),
      );

      let mut template = garage_keys();
      for (field, key) in garage.keys.iter().chain(&claim.keys) {
        template.insert(field.clone(), key.clone().into());
      }
      template.insert("name".into(), secret.clone().into());
      template.insert("includeBucketName".into(), true.into());
      template
        .entry("additionalData")
        .or_insert(json!({ "S3_FORCE_PATH_STYLE": "true" }));

      let key = owned(
        app,
        GARAGE,
        "GarageKey",
        &secret,
        json!({ "spec": {
          "clusterRef": cluster,
          "name": alias,
          "neverExpires": true,
          "bucketPermissions": [{
            "bucketRef": { "name": name },
            "read": true,
            "write": true,
          }],
          "secretTemplate": template,
        }}),
      );

      out
        .checks
        .push(Check::on(CONDITION, &bucket, ReadyWhen::Condition("Ready")));
      out
        .checks
        .push(Check::on(CONDITION, &key, ReadyWhen::Condition("Ready")));
      out.objects.push(bucket);
      out.objects.push(key);
      out.env_from.push(secret_env_from(&secret, false));
    }
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use std::collections::BTreeMap;

  use super::*;
  use crate::k8s::{
    crd::Garage,
    providers::test::{app, find},
  };

  fn spec(keys: BTreeMap<String, String>) -> StorageProviderSpec {
    StorageProviderSpec {
      garage: Some(Garage {
        cluster: "garage".into(),
        cluster_namespace: "garage".into(),
        keys,
      }),
      ..Default::default()
    }
  }

  #[test]
  fn garage_creates_bucket_and_key() {
    let out = spec(BTreeMap::new())
      .contribute(&app(json!({ "image": "nginx" })), &StorageClaim::default())
      .unwrap();

    let bucket = find(&out.objects, "GarageBucket", "web");
    assert_eq!(bucket.metadata.namespace.as_deref(), Some("apps"));
    assert_eq!(bucket.data["spec"]["globalAlias"], "apps-web");
    assert_eq!(bucket.data["spec"]["clusterRef"]["namespace"], "garage");

    let key = find(&out.objects, "GarageKey", "web-s3");
    let spec = &key.data["spec"];
    assert_eq!(
      spec["bucketPermissions"][0]["bucketRef"],
      json!({ "name": "web" })
    );
    assert_eq!(spec["clusterRef"]["namespace"], "garage");
    assert_eq!(spec["secretTemplate"]["name"], "web-s3");
    assert_eq!(spec["secretTemplate"]["accessKeyIdKey"], "S3_ACCESS_KEY");
    assert_eq!(
      spec["secretTemplate"]["additionalData"]["S3_FORCE_PATH_STYLE"],
      "true"
    );
    assert_eq!(out.env_from[0].secret_ref.as_ref().unwrap().name, "web-s3");
    assert_eq!(out.checks.len(), 2);
  }

  #[test]
  fn claim_keys_override_provider_keys() {
    let provider = BTreeMap::from([
      ("accessKeyIdKey".to_string(), "P_ID".to_string()),
      ("secretAccessKeyKey".to_string(), "P_SECRET".to_string()),
    ]);
    let claim = StorageClaim {
      provider: None,
      keys: BTreeMap::from([(
        "accessKeyIdKey".to_string(),
        "AWS_ACCESS_KEY_ID".to_string(),
      )]),
    };
    let out = spec(provider)
      .contribute(&app(json!({ "image": "nginx" })), &claim)
      .unwrap();
    let template = &find(&out.objects, "GarageKey", "web-s3").data["spec"]["secretTemplate"];
    assert_eq!(template["accessKeyIdKey"], "AWS_ACCESS_KEY_ID");
    assert_eq!(template["secretAccessKeyKey"], "P_SECRET");
  }
}
