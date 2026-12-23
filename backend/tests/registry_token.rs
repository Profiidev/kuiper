//! The public registry token endpoint without a cluster.
mod common;

use common::TestServer;
use reqwest::StatusCode;

#[tokio::test]
async fn registry_token_is_rate_limited() {
  common::prepare_env();
  let key = std::env::temp_dir().join(format!("kuiper-key-{}.pem", uuid::Uuid::new_v4()));
  unsafe {
    std::env::set_var("REGISTRY_HOST", "registry.test");
    std::env::set_var("REGISTRY_KEY_FILE", &key);
  }
  let server = TestServer::start().await;
  let mut statuses = Vec::new();
  // a burst of 100, refilled by 10 per second
  for _ in 0..150 {
    statuses.push(server.get("/registry/token").await.status());
  }
  assert_eq!(statuses[0], StatusCode::UNAUTHORIZED);
  assert!(
    statuses.contains(&StatusCode::TOO_MANY_REQUESTS),
    "expected a 429 among {statuses:?}"
  );
  let _ = std::fs::remove_file(key);
}
