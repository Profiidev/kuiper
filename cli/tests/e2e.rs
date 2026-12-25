//! Real deploys: the backend runs in-process next to k3s and Zot, the `kuiper` binary logs in
//! with a token from the browser code flow, pushes a local image with docker and creates and
//! redeploys an app. The cluster can not pull from Zot on the host, so the app never gets ready,
//! which covers the timeout of the rollout wait.
//!
//! Gated by the `e2e` feature, the nix build has no backend sources. Needs Docker.
//! Run with `cargo nextest run -p kuiper --all-features`.
#![cfg(feature = "e2e")]

#[path = "../../backend/tests/support/cluster.rs"]
mod cluster;
#[path = "../../backend/tests/common.rs"]
mod common;

use std::process::{Command, Output};

use cluster::{Options, Zot, provider, step};
use common::{TestServer, prepare_env};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tempfile::TempDir;

/// A tiny single platform image, pods never run it.
fn build_image(dir: &TempDir, tag: &str) {
  std::fs::write(
    dir.path().join("Dockerfile"),
    "FROM scratch\nCOPY tag /tag\n",
  )
  .unwrap();
  std::fs::write(dir.path().join("tag"), tag).unwrap();
  let status = Command::new("docker")
    .args(["build", "--quiet", "-t", tag])
    .arg(dir.path())
    .status()
    .unwrap();
  assert!(status.success(), "docker build");
}

fn kuiper(config: &TempDir, args: &[&str]) -> Output {
  let output = Command::new(env!("CARGO_BIN_EXE_kuiper"))
    .arg("--config")
    .arg(config.path().join("config.json"))
    .args(args)
    .output()
    .unwrap();
  eprintln!(
    "kuiper {args:?}\n{}{}",
    String::from_utf8_lossy(&output.stdout),
    String::from_utf8_lossy(&output.stderr)
  );
  output
}

/// The token the CLI gets from the browser login.
async fn cli_token(server: &TestServer) -> String {
  let code: Value = server.post_empty("/cli").await.json().await.unwrap();
  let code = code["code"].as_str().unwrap();
  let resp = reqwest::Client::new()
    .put(server.url(&format!("/cli?code={code}")))
    .send()
    .await
    .unwrap();
  assert_eq!(resp.status(), StatusCode::OK);
  resp.text().await.unwrap()
}

// docker blocks its thread while the daemon asks the backend for tokens
#[tokio::test(flavor = "multi_thread")]
async fn k8s_cli_deploys_and_redeploys() {
  prepare_env();
  let zot = Zot::prepare();
  let (cluster, keep) = cluster::start(Options::default()).await;
  let (server, _) = TestServer::with_admin(TestServer::boot(keep).await).await;
  let _zot = zot.start(server.port).await;
  let url = format!("http://localhost:{}/", server.port);
  let config = TempDir::new().unwrap();

  let out = kuiper(&config, &["--url", &url, "login", "kpr_wrong"]);
  assert!(!out.status.success());
  let token = cli_token(&server).await;
  assert!(
    kuiper(&config, &["--url", &url, "login", &token])
      .status
      .success()
  );
  step("logged in");

  // the CLI token may list the providers to pick from
  cluster
    .apply(provider(
      "IngressProvider",
      "traefik",
      json!({ "default": true, "traefik": { "ingressClass": "traefik", "entrypoints": ["websecure"] } }),
    ))
    .await;
  let providers: Value = reqwest::Client::new()
    .get(format!("{url}api/apps/providers"))
    .bearer_auth(&token)
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap()
    .json()
    .await
    .unwrap();
  assert!(
    providers
      .as_array()
      .unwrap()
      .iter()
      .any(|p| p["name"] == "traefik"),
    "{providers}"
  );

  let image = format!("kuiper-cli-e2e-{}", uuid::Uuid::new_v4());
  let build = TempDir::new().unwrap();
  build_image(&build, &format!("{image}:v1"));
  let out = kuiper(
    &config,
    &[
      "deploy",
      "demo",
      &format!("{image}:v1"),
      "--port",
      "80",
      "--host",
      "demo.test",
      "--env",
      "A=1",
      "--secret",
      "S=x",
      "--ingress",
      "traefik",
      "--cert",
      "none",
      "--dns",
      "none",
      "--no-wait",
    ],
  );
  assert!(out.status.success());
  let app: Value = server.get("/apps/demo").await.json().await.unwrap();
  assert_eq!(app["spec"]["image"], format!("{}/demo:v1", zot.host()));
  assert_eq!(app["spec"]["env"]["A"], "1");
  assert_eq!(app["spec"]["ports"][0]["port"], 80);
  assert_eq!(app["spec"]["hosts"][0]["host"], "demo.test");
  assert_eq!(app["spec"]["ingress"], "traefik");
  assert_eq!(app["spec"]["hosts"][0]["cert"], Value::Null);
  assert!(
    app["spec"]["hosts"][0]
      .as_object()
      .unwrap()
      .contains_key("dns"),
    "{app}"
  );
  let secrets: Value = server.get("/apps/demo/secrets").await.json().await.unwrap();
  assert_eq!(secrets["keys"], json!(["S"]));
  step("created");

  let out = kuiper(&config, &["apps"]);
  assert!(out.status.success());
  let table = String::from_utf8_lossy(&out.stdout);
  assert!(table.starts_with("NAME"), "{table}");
  assert!(table.contains("demo  "), "{table}");

  // restricted tokens only see the apps of their rules and create none
  let restricted = async |app: &str| {
    let rule =
      json!([{ "app": app, "pull": true, "push": false, "delete": false, "redeploy": false }]);
    let created: Value = server
      .post("/registry/tokens", json!({ "name": "ci", "rules": rule }))
      .await
      .json()
      .await
      .unwrap();
    created["token"].as_str().unwrap().to_string()
  };
  let http = reqwest::Client::new();
  let get = async |path: &str, token: &str| {
    http
      .get(server.url(path))
      .bearer_auth(token)
      .send()
      .await
      .unwrap()
  };
  // a rule may only name an existing app
  server
    .post(
      "/apps",
      json!({ "name": "other", "spec": { "image": "nginx" } }),
    )
    .await;
  let demo_only = restricted("demo").await;
  let other_only = restricted("other").await;
  let names = async |token: &str| -> Vec<String> {
    let apps: Value = get("/apps", token).await.json().await.unwrap();
    let mut names: Vec<String> = apps
      .as_array()
      .unwrap()
      .iter()
      .map(|a| a["name"].as_str().unwrap().to_string())
      .collect();
    names.sort();
    names
  };
  assert_eq!(names(&token).await, ["demo", "other"]);
  assert_eq!(names(&demo_only).await, ["demo"]);
  assert_eq!(get("/apps/demo", &demo_only).await.status(), StatusCode::OK);
  assert_eq!(
    get("/apps/demo", &other_only).await.status(),
    StatusCode::NOT_FOUND
  );
  let resp = http
    .post(server.url("/apps"))
    .bearer_auth(&demo_only)
    .json(&json!({ "name": "new", "spec": { "image": "nginx" } }))
    .send()
    .await
    .unwrap();
  assert_eq!(resp.status(), StatusCode::FORBIDDEN);
  // the CLI token may change an app, as for a public image, a restricted one may not
  let current: Value = get("/apps/demo", &token).await.json().await.unwrap();
  let update = async |token: &str| {
    http
      .put(server.url("/apps/demo"))
      .bearer_auth(token)
      .json(&json!({ "spec": current["spec"] }))
      .send()
      .await
      .unwrap()
      .status()
  };
  assert_eq!(update(&demo_only).await, StatusCode::FORBIDDEN);
  assert_eq!(update(&token).await, StatusCode::OK);
  step("restricted tokens");

  // the existing app gets the new tag, the pods can not pull it so the wait times out
  build_image(&build, &format!("{image}:v2"));
  let out = kuiper(
    &config,
    &[
      "deploy",
      "demo",
      &format!("{image}:v2"),
      "--port",
      "81",
      "--timeout",
      "20",
    ],
  );
  assert!(!out.status.success());
  let stderr = String::from_utf8_lossy(&out.stderr);
  assert!(stderr.contains("settings stay as they are"), "{stderr}");
  assert!(stderr.contains("not ready after 20s"), "{stderr}");
  let app: Value = server.get("/apps/demo").await.json().await.unwrap();
  assert_eq!(app["spec"]["image"], format!("{}/demo:v2", zot.host()));
  assert_eq!(app["spec"]["ports"][0]["port"], 80);
  assert!(app["status"]["redeployAt"].is_string(), "{app}");

  for tag in ["v1", "v2"] {
    let _ = Command::new("docker")
      .args([
        "rmi",
        &format!("{image}:{tag}"),
        &format!("{}/demo:{tag}", zot.host()),
      ])
      .output();
  }
}
