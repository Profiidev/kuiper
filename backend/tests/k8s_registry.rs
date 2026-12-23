//! End-to-end: the built-in registry. Zot with filesystem storage checks the tokens Kuiper
//! issues for personal access tokens and app pull logins, and Kuiper cleans up unused images.
//! Needs Docker. The cluster can not reach the registry on the host, so the app's pull login is
//! tried from the host.
#[path = "support/cluster.rs"]
mod cluster;
mod common;

use base64::{Engine, prelude::BASE64_STANDARD};
use chrono::{TimeDelta, Utc};
use cluster::{NS, Options, Zot, app_object, eventually, step};
use common::{TestServer, prepare_env};
use reqwest::StatusCode;
use serde_json::{Value, json};

const IMAGE: &str = "traefik/whoami:v1.10.4";
const OTHER_IMAGE: &str = "traefik/whoami:v1.10.3";

async fn images(server: &TestServer) -> Value {
  let resp = server.get("/registry/images").await;
  assert_eq!(resp.status(), StatusCode::OK);
  resp.json().await.unwrap()
}

fn repo<'a>(images: &'a Value, name: &str) -> Option<&'a Value> {
  images
    .as_array()
    .unwrap()
    .iter()
    .find(|r| r["name"] == name)
}

// docker blocks its thread while the daemon asks the backend for tokens
#[tokio::test(flavor = "multi_thread")]
async fn k8s_registry_tokens_pull_logins_and_cleanup() {
  prepare_env();
  let zot = Zot::prepare();
  // every image not deployed counts as unused at once
  unsafe {
    std::env::set_var("REGISTRY_KEEP_DAYS", "0");
    std::env::set_var("REGISTRY_KEEP_DEPLOYS", "1");
  }
  let (cluster, keep) = cluster::start(Options::default()).await;
  let (server, admin) = TestServer::with_admin(TestServer::boot(keep).await).await;
  let _zot = zot.start(server.port).await;

  let info: Value = server.get("/registry/info").await.json().await.unwrap();
  assert_eq!(info["host"], zot.host());

  // logins
  assert!(
    !zot.login("admin", "hunter2pass"),
    "passwords are no registry login"
  );
  let resp = server
    .post(
      "/registry/tokens",
      json!({ "name": "past", "expires_at": (Utc::now() - TimeDelta::hours(1)).to_rfc3339() }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
  let created: Value = server
    .post("/registry/tokens", json!({ "name": "laptop" }))
    .await
    .json()
    .await
    .unwrap();
  let token = created["token"].as_str().unwrap().to_string();
  assert!(token.starts_with("kpr_"));
  let listed: Value = server.get("/registry/tokens").await.json().await.unwrap();
  assert_eq!(listed[0]["name"], "laptop");
  assert!(listed[0].get("token").is_none());
  assert!(!zot.login("admin", "kpr_wrong"));
  assert!(zot.login("admin", &token));
  step("logged in");

  // pushes only reach repositories of apps the user may access
  assert!(!zot.push(IMAGE, "web", "1"), "no app web yet");
  cluster
    .apply(app_object(
      NS,
      "web",
      json!({
        "image": format!("{}/web:1", zot.host()),
        "ports": [{ "name": "http", "port": 80 }],
        "access": { "users": [admin] },
      }),
    ))
    .await;
  assert!(zot.push(IMAGE, "web", "1"));
  assert!(zot.push(OTHER_IMAGE, "web/api", "1"));
  step("pushed");

  // the app pulls with its own login and pins the digest of the registry
  let redeploy = json!({ "metadata": { "annotations": {
    "kuiper.profidev.io/redeploy-at": Utc::now().to_rfc3339()
  } } });
  cluster
    .api("kuiper.profidev.io/v1alpha1", "App", Some(NS))
    .await
    .patch(
      "web",
      &kube::api::PatchParams::default(),
      &kube::api::Patch::Merge(&redeploy),
    )
    .await
    .unwrap();
  eventually("the digest is resolved", 120, async || {
    let app = cluster.app(NS, "web").await;
    app.data["status"]["digest"].is_string()
  })
  .await;
  let app = cluster.app(NS, "web").await;
  let digest = app.data["status"]["digest"].as_str().unwrap().to_string();
  let deployment = cluster
    .wait_for("apps/v1", "Deployment", Some(NS), "web")
    .await;
  let pod = &deployment.data["spec"]["template"]["spec"];
  assert_eq!(
    pod["containers"][0]["image"],
    format!("{}/web:1@{digest}", zot.host())
  );
  assert!(
    pod["imagePullSecrets"]
      .as_array()
      .unwrap()
      .iter()
      .any(|s| s["name"] == "web-registry")
  );
  let pull_secrets: Value = server.get("/apps/pull-secrets").await.json().await.unwrap();
  assert!(
    !pull_secrets
      .as_array()
      .unwrap()
      .iter()
      .any(|s| s == "web-registry")
  );

  let config = cluster
    .secret_value(NS, "web-registry", ".dockerconfigjson")
    .await
    .unwrap();
  let config: Value = serde_json::from_str(&config).unwrap();
  let auth = config["auths"][zot.host()]["auth"].as_str().unwrap();
  let auth = String::from_utf8(BASE64_STANDARD.decode(auth).unwrap()).unwrap();
  let (user, password) = auth.split_once(':').unwrap();
  assert_eq!(user, "app/web");
  assert!(!zot.login(user, "wrong"));
  assert!(zot.login(user, password));
  assert!(zot.pull("web", "1"), "the app pulls its image");
  assert!(!zot.push(IMAGE, "web", "2"), "the app login can not push");
  assert!(zot.login("admin", &token));
  step("pull login checked");

  // the deployed image is protected and in use; the other repository is not
  let list = images(&server).await;
  let web = repo(&list, "web").unwrap();
  assert_eq!(web["app"], "web");
  let image = &web["images"][0];
  assert_eq!(image["digest"], digest);
  assert_eq!(image["in_use"], true);
  assert_eq!(image["tags"], json!(["1"]), "protect tags are hidden");
  assert!(image["size"].as_u64().unwrap() > 0);
  let resp = server
    .delete_empty(&format!("/registry/images?repository=web&digest={digest}"))
    .await;
  assert_eq!(
    resp.status(),
    StatusCode::CONFLICT,
    "the running image stays"
  );

  // a deleted app triggers the cleanup: unused images and repositories of deleted apps go
  cluster
    .apply(app_object(
      NS,
      "tmp",
      json!({ "image": "nginx", "access": { "users": [admin] } }),
    ))
    .await;
  assert_eq!(
    server.delete_empty("/apps/tmp").await.status(),
    StatusCode::OK
  );
  eventually("the unused image is removed", 120, async || {
    let list = images(&server).await;
    repo(&list, "web/api").is_some_and(|r| r["images"].as_array().unwrap().is_empty())
  })
  .await;
  let list = images(&server).await;
  assert_eq!(repo(&list, "web").unwrap()["images"][0]["digest"], digest);
  step("cleanup kept the deployed image");

  assert_eq!(
    server.delete_empty("/apps/web").await.status(),
    StatusCode::OK
  );
  cluster
    .wait_gone("kuiper.profidev.io/v1alpha1", "App", Some(NS), "web")
    .await;
  // a new app of the same name starts without the old images
  cluster
    .apply(app_object(
      NS,
      "web",
      json!({ "image": "nginx", "access": { "users": [admin] } }),
    ))
    .await;
  eventually(
    "the repositories of the deleted app are removed",
    120,
    async || !zot.pull("web", "1"),
  )
  .await;
  assert!(images(&server).await.as_array().unwrap().is_empty());

  // a deleted token no longer logs in
  let id = created["info"]["id"].as_str().unwrap();
  assert_eq!(
    server
      .delete_empty(&format!("/registry/tokens/{id}"))
      .await
      .status(),
    StatusCode::OK
  );
  assert!(!zot.login("admin", &token));
}
