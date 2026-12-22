//! End-to-end: the webhook re-resolves the tag of the image in a registry and only rolls the
//! pods when the digest changed. Uses a plain HTTP registry next to k3s; needs Docker.
#[path = "support/cluster.rs"]
mod cluster;
mod common;

use cluster::{app_object, eventually};
use common::{TestServer, prepare_env};
use reqwest::StatusCode;
use serde_json::{Value, json};

const NS: &str = "hooks";

#[tokio::test]
async fn k8s_webhook_redeploys_on_new_digest() {
  prepare_env();
  let (cluster, keep) = cluster::start(true).await;
  let (server, admin) = TestServer::with_admin(TestServer::boot(keep).await).await;

  let image = cluster
    .push_image("traefik/whoami:v1.10.4", "whoami", "latest")
    .await;
  cluster
    .apply(json!({ "apiVersion": "v1", "kind": "Namespace", "metadata": { "name": NS } }))
    .await;
  cluster
    .apply(app_object(
      NS,
      "app",
      json!({
        "image": image,
        "ports": [{ "name": "http", "port": 80 }],
        "access": { "users": [admin] },
      }),
    ))
    .await;
  let app = cluster.wait_ready(NS, "app").await;
  let first = app.data["status"]["digest"].as_str().unwrap().to_string();
  assert_eq!(app.data["status"]["history"].as_array().unwrap().len(), 1);

  let hook: Value = server
    .get(&format!("/apps/{NS}/app/webhook"))
    .await
    .json()
    .await
    .unwrap();
  let token = hook["token"].as_str().unwrap().to_string();
  assert!(
    hook["url"]
      .as_str()
      .unwrap()
      .ends_with(&format!("/api/webhook/{NS}/app"))
  );

  let resp = server
    .post_bearer(&format!("/webhook/{NS}/app"), "wrong")
    .await;
  assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

  // the same digest is no new deploy
  let resp = server
    .post_bearer(&format!("/webhook/{NS}/app"), &token)
    .await;
  assert_eq!(resp.status(), StatusCode::ACCEPTED);
  eventually("the redeploy request is handled", 60, async || {
    let app = cluster.app(NS, "app").await;
    let requested = app.metadata.annotations.clone().unwrap_or_default();
    let requested = requested.get("kuiper.profidev.io/redeploy-at").cloned();
    requested.is_some() && app.data["status"]["redeployAt"].as_str() == requested.as_deref()
  })
  .await;
  let app = cluster.app(NS, "app").await;
  assert_eq!(app.data["status"]["digest"], first);
  assert_eq!(app.data["status"]["history"].as_array().unwrap().len(), 1);

  // a new image under the same tag rolls the deployment
  cluster
    .push_image("traefik/whoami:v1.11.0", "whoami", "latest")
    .await;
  let resp = server
    .post_bearer(&format!("/webhook/{NS}/app"), &token)
    .await;
  assert_eq!(resp.status(), StatusCode::ACCEPTED);
  eventually("the new digest is deployed", 120, async || {
    let app = cluster.app(NS, "app").await;
    app.data["status"]["digest"]
      .as_str()
      .is_some_and(|d| d != first)
  })
  .await;
  let app = cluster.app(NS, "app").await;
  let second = app.data["status"]["digest"].as_str().unwrap().to_string();
  assert_eq!(app.data["status"]["history"][0]["reason"], "Redeploy");
  let deploy = cluster
    .wait_for("apps/v1", "Deployment", Some(NS), "app")
    .await;
  let running = deploy.data["spec"]["template"]["spec"]["containers"][0]["image"].clone();
  assert_eq!(running, json!(format!("{image}@{second}")));
  cluster.wait_ready(NS, "app").await;

  // a regenerated token replaces the old one
  let hook: Value = server
    .post_empty(&format!("/apps/{NS}/app/webhook"))
    .await
    .json()
    .await
    .unwrap();
  assert_ne!(hook["token"], token);
  let resp = server
    .post_bearer(&format!("/webhook/{NS}/app"), &token)
    .await;
  assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

  // a manual redeploy works like the webhook
  let resp = server.post_empty(&format!("/apps/{NS}/app/redeploy")).await;
  assert_eq!(resp.status(), StatusCode::OK);
}
