//! The public webhook endpoint without a cluster: what it answers before reading from Kubernetes.
mod common;

use common::TestServer;

/// Apps the rules of these tests name.
const APPS: &[&str] = &["web", "api", "db"];
use reqwest::StatusCode;
use serde_json::{Value, json};

async fn token(server: &TestServer, rules: Value) -> String {
  let created: Value = server
    .post("/registry/tokens", json!({ "name": "ci", "rules": rules }))
    .await
    .json()
    .await
    .unwrap();
  created["token"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn wrong_tokens_are_rejected() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  for token in ["some-token", "kpr_unknown"] {
    let resp = server.post_bearer("/webhook/web", token).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "token {token}");
  }
}

#[tokio::test]
async fn invalid_app_names_are_rejected_before_the_cluster() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  let token = token(&server, Value::Null).await;
  // without a cluster a valid name would answer 503, so 404 shows the name check came first
  for name in ["Not_Valid", "-a", "pull-secrets", &"a".repeat(64)] {
    let resp = server
      .post_bearer(&format!("/webhook/{name}"), &token)
      .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND, "name {name}");
  }
}

#[tokio::test]
async fn restricted_tokens_need_a_redeploy_rule() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  let rule = |app: &str, redeploy: bool| json!({ "app": app, "pull": true, "push": true, "delete": true, "redeploy": redeploy });
  let token = token(&server, json!([rule("web", false), rule("api", true)])).await;
  for name in ["web", "other"] {
    let resp = server
      .post_bearer(&format!("/webhook/{name}"), &token)
      .await;
    assert_eq!(resp.status(), StatusCode::NOT_FOUND, "name {name}");
  }
  // allowed by the rule, so the request reaches the (missing) cluster
  let resp = server.post_bearer("/webhook/api", &token).await;
  assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn webhook_is_rate_limited() {
  let server = TestServer::start().await;
  let mut statuses = Vec::new();
  for _ in 0..40 {
    statuses.push(server.post_bearer("/webhook/Invalid", "t").await.status());
  }
  assert!(
    statuses.contains(&StatusCode::TOO_MANY_REQUESTS),
    "expected a 429 among {statuses:?}"
  );
}
