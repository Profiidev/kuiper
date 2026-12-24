//! Access tokens and their app rules through the API.
mod common;

use common::TestServer;

/// Apps the rules of these tests name.
const APPS: &[&str] = &["web", "api", "db"];
use reqwest::StatusCode;
use serde_json::{Value, json};

fn rule(app: &str) -> Value {
  json!({ "app": app, "pull": true, "push": false, "delete": false, "redeploy": true })
}

async fn list(server: &TestServer) -> Value {
  server.get("/registry/tokens").await.json().await.unwrap()
}

#[tokio::test]
async fn tokens_keep_their_rules() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  let created: Value = server
    .post(
      "/registry/tokens",
      json!({ "name": "ci", "rules": [rule("web")] }),
    )
    .await
    .json()
    .await
    .unwrap();
  assert_eq!(created["info"]["rules"], json!([rule("web")]));
  let unrestricted: Value = server
    .post("/registry/tokens", json!({ "name": "laptop" }))
    .await
    .json()
    .await
    .unwrap();
  assert!(unrestricted["info"]["rules"].is_null());

  let id = created["info"]["id"].as_str().unwrap();
  let listed = list(&server).await;
  let find = |listed: &Value, id: &str| {
    listed
      .as_array()
      .unwrap()
      .iter()
      .find(|t| t["id"] == id)
      .unwrap()["rules"]
      .clone()
  };
  assert_eq!(find(&listed, id), json!([rule("web")]));

  let resp = server
    .put(
      &format!("/registry/tokens/{id}"),
      json!({ "name": "ci", "rules": [rule("api"), rule("db")] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert_eq!(
    find(&list(&server).await, id),
    json!([rule("api"), rule("db")])
  );

  let resp = server
    .put(
      &format!("/registry/tokens/{id}"),
      json!({ "name": "ci", "rules": null }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert!(find(&list(&server).await, id).is_null());

  // a restricted token without rules may do nothing, but stays restricted
  let resp = server
    .put(
      &format!("/registry/tokens/{id}"),
      json!({ "name": "ci", "rules": [] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert_eq!(find(&list(&server).await, id), json!([]));
}

#[tokio::test]
async fn invalid_rules_are_refused() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  let too_many: Vec<Value> = (0..101).map(|i| rule(&format!("app-{i}"))).collect();
  for rules in [
    json!([rule("Not_Valid")]),
    json!([rule("web"), rule("web")]),
    json!(too_many),
    // no such app
    json!([rule("web"), rule("missing")]),
  ] {
    let resp = server
      .post("/registry/tokens", json!({ "name": "ci", "rules": rules }))
      .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
  }
  assert_eq!(list(&server).await, json!([]));

  let created: Value = server
    .post("/registry/tokens", json!({ "name": "ci" }))
    .await
    .json()
    .await
    .unwrap();
  let id = created["info"]["id"].as_str().unwrap();
  let resp = server
    .put(
      &format!("/registry/tokens/{id}"),
      json!({ "name": "ci", "rules": [rule("web"), rule("web")] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn only_own_tokens_can_be_updated() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  let resp = server
    .put(
      &format!("/registry/tokens/{}", uuid::Uuid::new_v4()),
      json!({ "name": "ci" }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

async fn create(server: &TestServer, name: &str) -> Value {
  server
    .post("/registry/tokens", json!({ "name": name }))
    .await
    .json()
    .await
    .unwrap()
}

#[tokio::test]
async fn tokens_can_be_read_and_edited() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  let created = create(&server, "ci").await;
  let id = created["info"]["id"].as_str().unwrap();
  let path = format!("/registry/tokens/{id}");

  let info: Value = server.get(&path).await.json().await.unwrap();
  assert_eq!(info["name"], "ci");
  assert!(info["rules"].is_null());
  let resp = server
    .get(&format!("/registry/tokens/{}", uuid::Uuid::new_v4()))
    .await;
  assert_eq!(resp.status(), StatusCode::NOT_FOUND);

  let expires = (chrono::Utc::now() + chrono::TimeDelta::days(7)).to_rfc3339();
  let resp = server
    .put(
      &path,
      json!({ "name": "  deploy  ", "expires_at": expires, "rules": [rule("web")] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  let info: Value = server.get(&path).await.json().await.unwrap();
  assert_eq!(info["name"], "deploy");
  assert!(info["expires_at"].is_string());
  assert_eq!(info["rules"], json!([rule("web")]));

  let past = (chrono::Utc::now() - chrono::TimeDelta::days(1)).to_rfc3339();
  for body in [
    json!({ "name": "ci", "expires_at": past }),
    json!({ "name": "  " }),
  ] {
    assert_eq!(
      server.put(&path, body).await.status(),
      StatusCode::BAD_REQUEST
    );
  }
  // a refused edit changes nothing
  let info: Value = server.get(&path).await.json().await.unwrap();
  assert_eq!(info["name"], "deploy");
}

#[tokio::test]
async fn regenerated_tokens_replace_the_old_secret() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  let created = create(&server, "ci").await;
  let old = created["token"].as_str().unwrap().to_string();
  let id = created["info"]["id"].as_str().unwrap();

  let regenerated: Value = server
    .post_empty(&format!("/registry/tokens/{id}/regenerate"))
    .await
    .json()
    .await
    .unwrap();
  let new = regenerated["token"].as_str().unwrap();
  assert!(new.starts_with("kpr_"));
  assert_ne!(new, old);
  assert_eq!(regenerated["info"]["name"], "ci");

  // the webhook answers 401 to an unknown token, the missing cluster 503 to a valid one
  let resp = server.post_bearer("/webhook/web", &old).await;
  assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
  let resp = server.post_bearer("/webhook/web", new).await;
  assert_eq!(resp.status(), StatusCode::SERVICE_UNAVAILABLE);

  let resp = server
    .post_empty(&format!(
      "/registry/tokens/{}/regenerate",
      uuid::Uuid::new_v4()
    ))
    .await;
  assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn delete_expired_keeps_valid_tokens() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(APPS).await).await;
  create(&server, "ci").await;
  let resp: Value = server
    .delete_empty("/registry/tokens/expired")
    .await
    .json()
    .await
    .unwrap();
  assert_eq!(resp, json!({ "deleted": 0 }));
  assert_eq!(list(&server).await.as_array().unwrap().len(), 1);
}
