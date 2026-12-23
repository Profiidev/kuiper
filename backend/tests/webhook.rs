//! The public webhook endpoint without a cluster: what it answers before reading from Kubernetes.
mod common;

use common::TestServer;
use reqwest::StatusCode;

#[tokio::test]
async fn invalid_app_names_are_rejected_before_the_cluster() {
  let server = TestServer::start().await;
  // without a cluster a valid name would answer 503, so 401 shows the name check came first
  for name in ["Not_Valid", "-a", "pull-secrets", &"a".repeat(64)] {
    let resp = server
      .post_bearer(&format!("/webhook/{name}"), "some-token")
      .await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED, "name {name}");
  }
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
