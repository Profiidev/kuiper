//! Access tokens and their app rules through the API.
mod common;

use common::TestServer;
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
  let (server, _) = TestServer::start_with_admin().await;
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
      json!({ "rules": [rule("api"), rule("db")] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert_eq!(
    find(&list(&server).await, id),
    json!([rule("api"), rule("db")])
  );

  let resp = server
    .put(&format!("/registry/tokens/{id}"), json!({ "rules": null }))
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert!(find(&list(&server).await, id).is_null());

  // a restricted token without rules may do nothing, but stays restricted
  let resp = server
    .put(&format!("/registry/tokens/{id}"), json!({ "rules": [] }))
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert_eq!(find(&list(&server).await, id), json!([]));
}

#[tokio::test]
async fn invalid_rules_are_refused() {
  let (server, _) = TestServer::start_with_admin().await;
  let too_many: Vec<Value> = (0..101).map(|i| rule(&format!("app-{i}"))).collect();
  for rules in [
    json!([rule("Not_Valid")]),
    json!([rule("web"), rule("web")]),
    json!(too_many),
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
      json!({ "rules": [rule("web"), rule("web")] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn only_own_tokens_can_be_updated() {
  let (server, _) = TestServer::start_with_admin().await;
  let resp = server
    .put(
      &format!("/registry/tokens/{}", uuid::Uuid::new_v4()),
      json!({ "rules": null }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}
