//! The browser login of the CLI and access tokens on the app API.
mod common;

use chrono::{DateTime, TimeDelta, Utc};
use common::{TestServer, prepare_env};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

async fn exchange(server: &TestServer, code: &str) -> reqwest::Response {
  Client::new()
    .put(server.url(&format!("/cli?code={code}")))
    .send()
    .await
    .unwrap()
}

async fn new_code(server: &TestServer) -> String {
  let resp = server.post_empty("/cli").await;
  assert_eq!(resp.status(), StatusCode::OK);
  let body: Value = resp.json().await.unwrap();
  body["code"].as_str().unwrap().to_string()
}

async fn cli_tokens(server: &TestServer) -> Vec<Value> {
  let tokens: Value = server.get("/registry/tokens").await.json().await.unwrap();
  tokens.as_array().unwrap().clone()
}

/// The token expires `days` from now, give or take a minute.
fn assert_days(token: &Value, days: i64) {
  let expires = DateTime::parse_from_rfc3339(token["expires_at"].as_str().unwrap()).unwrap();
  let left = expires.with_timezone(&Utc) - Utc::now();
  assert!(
    (left - TimeDelta::days(days)).num_seconds().abs() < 60,
    "{token}"
  );
}

async fn get(server: &TestServer, path: &str, token: &str) -> StatusCode {
  Client::new()
    .get(server.url(path))
    .bearer_auth(token)
    .send()
    .await
    .unwrap()
    .status()
}

#[tokio::test]
async fn codes_need_a_session_and_work_once() {
  let (server, _) = TestServer::start_with_admin().await;
  let code = new_code(&server).await;

  let resp = exchange(&server, &code).await;
  assert_eq!(resp.status(), StatusCode::OK);
  let token = resp.text().await.unwrap();
  assert!(token.starts_with("kpr_"), "{token}");
  assert_eq!(
    exchange(&server, &code).await.status(),
    StatusCode::BAD_REQUEST
  );
  assert_eq!(
    exchange(&server, &uuid::Uuid::new_v4().to_string())
      .await
      .status(),
    StatusCode::BAD_REQUEST
  );
  assert_ne!(
    exchange(&server, "not-a-uuid").await.status(),
    StatusCode::OK
  );

  // an unrestricted token that expires after 30 days, revocable like any other
  let cli = &cli_tokens(&server).await[0];
  assert!(cli["name"].as_str().unwrap().starts_with("CLI-"), "{cli}");
  assert!(cli["rules"].is_null(), "{cli}");
  assert_days(cli, 30);

  server.clear_cookies();
  // centaurus answers a missing session with 400
  assert!(server.post_empty("/cli").await.status().is_client_error());
}

#[tokio::test]
async fn access_tokens_work_on_the_app_api() {
  let (server, _) = TestServer::with_admin(TestServer::start_with_apps(&["web"]).await).await;
  let token = exchange(&server, &new_code(&server).await)
    .await
    .text()
    .await
    .unwrap();
  let created: Value = server
    .post(
      "/registry/tokens",
      json!({ "name": "ci", "rules": [{ "app": "web", "pull": true, "push": true, "delete": false, "redeploy": true }] }),
    )
    .await
    .json()
    .await
    .unwrap();
  let restricted = created["token"].as_str().unwrap().to_string();
  server.clear_cookies();

  assert_eq!(get(&server, "/registry/info", &token).await, StatusCode::OK);
  assert_eq!(
    get(&server, "/registry/info", &restricted).await,
    StatusCode::OK
  );
  assert_eq!(
    get(&server, "/registry/info", "kpr_wrong").await,
    StatusCode::UNAUTHORIZED
  );
  assert_eq!(
    get(&server, "/registry/info", "not-a-jwt").await,
    StatusCode::UNAUTHORIZED
  );
  assert!(
    server
      .get("/registry/info")
      .await
      .status()
      .is_client_error()
  );
  // only some endpoints take access tokens
  assert_eq!(
    get(&server, "/registry/tokens", &token).await,
    StatusCode::UNAUTHORIZED
  );
  // a restricted token sees no app outside its rules, before the cluster is asked
  assert_eq!(
    get(&server, "/apps/other", &restricted).await,
    StatusCode::NOT_FOUND
  );

  let create = async |token: &str, name: &str| {
    Client::new()
      .post(server.url("/apps"))
      .bearer_auth(token)
      .json(&json!({ "name": name, "spec": { "image": "nginx" } }))
      .send()
      .await
      .unwrap()
      .status()
  };
  assert_eq!(create(&restricted, "web").await, StatusCode::FORBIDDEN);
  assert_eq!(create("kpr_wrong", "web").await, StatusCode::UNAUTHORIZED);
  // past the auth: the name is checked before the cluster is needed
  assert_eq!(create(&token, "Bad").await, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn tokens_need_the_create_permission() {
  let (server, _) = TestServer::start_with_admin().await;
  let password = server.encrypt_password("memberpassword1").await;
  let resp = server
    .post(
      "/user/management",
      json!({ "name": "Member", "email": "member@example.com", "password": password }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  server.clear_cookies();
  assert_eq!(
    server
      .login("member@example.com", "memberpassword1")
      .await
      .status(),
    StatusCode::OK
  );
  let token = exchange(&server, &new_code(&server).await)
    .await
    .text()
    .await
    .unwrap();
  server.clear_cookies();
  let status = Client::new()
    .post(server.url("/apps"))
    .bearer_auth(&token)
    .json(&json!({ "name": "web", "spec": { "image": "nginx" } }))
    .send()
    .await
    .unwrap()
    .status();
  assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn the_token_lifetime_is_configurable() {
  prepare_env();
  unsafe {
    std::env::set_var("CLI_TOKEN_DAYS", "2");
  }
  let (server, _) = TestServer::with_admin(TestServer::boot(Vec::new()).await).await;
  let resp = exchange(&server, &new_code(&server).await).await;
  assert_eq!(resp.status(), StatusCode::OK);
  assert_days(&cli_tokens(&server).await[0], 2);
}
