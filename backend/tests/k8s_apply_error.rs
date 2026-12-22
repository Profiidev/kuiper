//! End-to-end: an object the cluster rejects shows on the app instead of the status of the last
//! spec that applied. Needs Docker.
#[path = "support/cluster.rs"]
mod cluster;
mod common;

use cluster::{NS, Options, app_object, eventually, step};
use common::{TestServer, prepare_env};
use kube::api::ListParams;
use serde_json::json;

#[tokio::test]
async fn k8s_apply_error_is_shown() {
  prepare_env();
  let (cluster, keep) = cluster::start(Options::default()).await;
  let _server = TestServer::boot(keep).await;

  let spec = |mode: &str| {
    json!({
      "image": "traefik/whoami@sha256:1699d99cb4b9acc17f74ca670b3d8d0b7ba27c948b3445f0593b58ebece92f04",
      "ports": [{ "name": "http", "port": 80 }],
      "env": { "MODE": mode },
    })
  };
  cluster.apply(app_object(NS, "app", spec("one"))).await;
  cluster.wait_ready(NS, "app").await;
  step("app ready");

  // the API server rejects the next env ConfigMap, like an outdated CRD rejects a field
  cluster
    .apply(json!({
      "apiVersion": "admissionregistration.k8s.io/v1",
      "kind": "ValidatingAdmissionPolicy",
      "metadata": { "name": "deny-env" },
      "spec": {
        "matchConstraints": { "resourceRules": [{
          "apiGroups": [""], "apiVersions": ["v1"], "operations": ["CREATE", "UPDATE"],
          "resources": ["configmaps"],
        }]},
        "validations": [{
          "expression": "!has(object.data) || !('MODE' in object.data) || object.data['MODE'] != 'two'",
          "message": "MODE two is not allowed",
        }],
      },
    }))
    .await;
  cluster
    .apply(json!({
      "apiVersion": "admissionregistration.k8s.io/v1",
      "kind": "ValidatingAdmissionPolicyBinding",
      "metadata": { "name": "deny-env" },
      "spec": { "policyName": "deny-env", "validationActions": ["Deny"] },
    }))
    .await;

  cluster.apply(app_object(NS, "app", spec("two"))).await;
  let app = cluster
    .wait_condition(NS, "app", "Ready", "False", 120)
    .await;
  let ready = app.data["status"]["conditions"]
    .as_array()
    .unwrap()
    .iter()
    .find(|c| c["type"] == "Ready")
    .unwrap()
    .clone();
  assert_eq!(ready["reason"], "ApplyFailed", "{ready}");
  assert!(
    ready["message"]
      .as_str()
      .unwrap()
      .contains("MODE two is not allowed"),
    "{ready}"
  );
  step("apply error shown");

  // and as an event of the app, the events card of the UI lists it
  let events = cluster.api("v1", "Event", Some(NS)).await;
  eventually("ApplyFailed event", 30, async || {
    events
      .list(&ListParams::default())
      .await
      .unwrap()
      .iter()
      .any(|e| {
        e.data["involvedObject"]["kind"] == "App"
          && e.data["involvedObject"]["name"] == "app"
          && e.data["reason"] == "ApplyFailed"
          && e.data["type"] == "Warning"
          && e.data["message"]
            .as_str()
            .is_some_and(|m| m.contains("MODE two is not allowed"))
      })
  })
  .await;
  step("apply error event");
}
