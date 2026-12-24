//! End-to-end: the webhook re-resolves the tag of the image in a registry and only rolls the
//! pods when the digest changed. Uses a plain HTTP registry next to k3s; needs Docker.
#[path = "support/cluster.rs"]
mod cluster;
mod common;

use cluster::{NS, Options, app_object, eventually, step};
use common::{TestServer, prepare_env};
use reqwest::StatusCode;
use serde_json::{Value, json};

#[tokio::test]
async fn k8s_webhook_redeploys_on_new_digest() {
  prepare_env();
  let (cluster, keep) = cluster::start(Options {
    registry: true,
    ..Default::default()
  })
  .await;
  let (server, admin) = TestServer::with_admin(TestServer::boot(keep).await).await;

  let image = cluster
    .push_image("traefik/whoami:v1.10.4", "whoami", "latest")
    .await;
  step("image pushed");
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
  step("app ready");
  let first = app.data["status"]["digest"].as_str().unwrap().to_string();
  assert_eq!(app.data["status"]["history"].as_array().unwrap().len(), 1);

  let hook: Value = server.get("/apps/app/webhook").await.json().await.unwrap();
  assert!(hook["url"].as_str().unwrap().ends_with("/api/webhook/app"));
  let token = async |rules: Value| {
    let created: Value = server
      .post("/registry/tokens", json!({ "name": "ci", "rules": rules }))
      .await
      .json()
      .await
      .unwrap();
    created["token"].as_str().unwrap().to_string()
  };
  let no_redeploy =
    token(json!([{ "app": "app", "pull": true, "push": true, "delete": true, "redeploy": false }]))
      .await;
  let token = token(Value::Null).await;

  let resp = server.post_bearer("/webhook/app", "kpr_wrong").await;
  assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
  let resp = server.post_bearer("/webhook/app", &no_redeploy).await;
  assert_eq!(resp.status(), StatusCode::NOT_FOUND);
  let resp = server.post_bearer("/webhook/missing", &token).await;
  assert_eq!(resp.status(), StatusCode::NOT_FOUND);
  // a tag needs the built-in registry, this test uses a plain one
  let resp = server
    .post_bearer_json("/webhook/app", &token, json!({ "tag": "v2" }))
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

  // the same digest is no new deploy
  let resp = server.post_bearer("/webhook/app", &token).await;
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
  let resp = server.post_bearer("/webhook/app", &token).await;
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

  // the webhook token of Kuiper 0.1 is removed
  assert!(
    cluster
      .secret_value(NS, "app-webhook", "token")
      .await
      .is_none()
  );

  // a manual redeploy works like the webhook
  let resp = server.post_empty("/apps/app/redeploy").await;
  assert_eq!(resp.status(), StatusCode::OK);

  // the rules of a deleted app go with it, a new app of that name gets none
  let rules = async || {
    let tokens: Value = server.get("/registry/tokens").await.json().await.unwrap();
    tokens
      .as_array()
      .unwrap()
      .iter()
      .map(|t| t["rules"].clone())
      .collect::<Vec<_>>()
  };
  assert!(
    rules()
      .await
      .iter()
      .any(|r| r.as_array().is_some_and(|r| r.len() == 1))
  );
  let resp = server.delete_empty("/apps/app").await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert!(rules().await.contains(&json!([])));
  let resp = server
    .post(
      "/registry/tokens",
      json!({ "name": "late", "rules": [{ "app": "app", "pull": true, "push": true, "delete": true, "redeploy": true }] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}
