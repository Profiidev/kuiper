//! End-to-end: the built-in registry. Zot with filesystem storage checks the tokens Kuiper
//! issues for personal access tokens and app pull logins, pushes before an app exists reserve
//! its name, and Kuiper cleans up unused images.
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
use uuid::Uuid;

const IMAGE: &str = "traefik/whoami:v1.10.4";
const OTHER_IMAGE: &str = "traefik/whoami:v1.10.3";

async fn images(server: &TestServer) -> Value {
  let resp = server.get("/registry/images").await;
  assert_eq!(resp.status(), StatusCode::OK);
  resp.json().await.unwrap()
}

/// A user with `app:create`, logged in to Kuiper and to the registry with a token of their own.
async fn member(server: &TestServer, zot: &Zot) -> Uuid {
  let password = server.encrypt_password("memberpassword1").await;
  let created: Value = server
    .post(
      "/user/management",
      json!({ "name": "Member", "email": "member@example.com", "password": password }),
    )
    .await
    .json()
    .await
    .unwrap();
  let member = Uuid::parse_str(created["uuid"].as_str().unwrap()).unwrap();
  let group: Value = server
    .post("/group", json!({ "name": "Creators" }))
    .await
    .json()
    .await
    .unwrap();
  let resp = server
    .put(
      "/group",
      json!({ "uuid": group["uuid"], "name": "Creators", "permissions": ["app:create"], "users": [member] }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  as_user(server, zot, "member@example.com", "memberpassword1").await;
  member
}

/// Logs in to Kuiper and to the registry with a fresh access token.
async fn as_user(server: &TestServer, zot: &Zot, email: &str, password: &str) {
  server.clear_cookies();
  assert_eq!(server.login(email, password).await.status(), StatusCode::OK);
  let created: Value = server
    .post("/registry/tokens", json!({ "name": "cli" }))
    .await
    .json()
    .await
    .unwrap();
  assert!(zot.login("user", created["token"].as_str().unwrap()));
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
    !zot.login("admin", "hunter2password"),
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

  // a push before the app exists reserves the name; apps own only the repository of their name
  assert!(zot.push(IMAGE, "stale", "1"), "admins may reserve");
  assert!(zot.push(IMAGE, "taken", "1"));
  assert!(!zot.push(IMAGE, "web/api", "1"), "no nested repositories");
  let member = member(&server, &zot).await;
  assert!(zot.push(IMAGE, "mine", "1"));
  assert!(!zot.push(IMAGE, "taken", "2"), "a foreign reservation");
  let spec = json!({ "image": format!("{}/taken:1", zot.host()) });
  let resp = server
    .post("/apps", json!({ "name": "taken", "spec": spec }))
    .await;
  assert_eq!(resp.status(), StatusCode::CONFLICT);
  let list = images(&server).await;
  assert_eq!(list.as_array().unwrap().len(), 1, "only own reservations");
  assert_eq!(
    repo(&list, "mine").unwrap()["reservation"]["owner"],
    json!(member)
  );
  let spec = json!({ "image": format!("{}/taken:1", zot.host()) });
  let resp = server
    .post("/apps", json!({ "name": "other", "spec": spec }))
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "only its own image");
  let spec = json!({ "image": format!("{}/mine:1", zot.host()) });
  let resp = server
    .post("/apps", json!({ "name": "mine", "spec": spec }))
    .await;
  assert_eq!(
    resp.status(),
    StatusCode::OK,
    "{}",
    resp.text().await.unwrap()
  );
  eventually(
    "the reservation became the app's repository",
    30,
    async || {
      let list = images(&server).await;
      repo(&list, "mine").is_some_and(|r| r["reservation"].is_null())
    },
  )
  .await;
  assert!(zot.push(IMAGE, "mine", "2"), "members of the app push");

  // admins see every reservation, take one over by creating the app, or release it
  as_user(&server, &zot, "admin@example.com", "hunter2password").await;
  let list = images(&server).await;
  assert_eq!(
    repo(&list, "taken").unwrap()["reservation"]["owner_name"],
    "admin"
  );
  assert_eq!(
    server
      .delete_empty("/registry/reservations?name=taken")
      .await
      .status(),
    StatusCode::OK
  );
  assert!(!zot.pull("taken", "1"), "a released name loses its images");
  assert!(repo(&images(&server).await, "taken").is_none());
  step("reserved");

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
  assert!(zot.push(OTHER_IMAGE, "web", "unused"));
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
  as_user(&server, &zot, "admin@example.com", "hunter2password").await;
  step("pull login checked");

  // a restricted token only pushes where its rules allow
  let restricted: Value = server
    .post(
      "/registry/tokens",
      json!({ "name": "ci", "rules": [{ "app": "web", "pull": true, "push": false, "delete": false, "redeploy": true }] }),
    )
    .await
    .json()
    .await
    .unwrap();
  let ci = restricted["token"].as_str().unwrap().to_string();
  assert!(zot.login("ci", &ci));
  assert!(zot.pull("web", "1"));
  assert!(!zot.push(IMAGE, "web", "3"), "the rule has no push");
  assert!(!zot.push(IMAGE, "unlisted", "1"), "no rule, no reservation");
  as_user(&server, &zot, "admin@example.com", "hunter2password").await;

  // the webhook points the app at a tag of its repository, then back
  let resp = server
    .post_bearer_json("/webhook/web", &ci, json!({ "tag": "unused" }))
    .await;
  assert_eq!(resp.status(), StatusCode::ACCEPTED);
  eventually("the tag is deployed", 120, async || {
    let app = cluster.app(NS, "web").await;
    app.data["spec"]["image"] == format!("{}/web:unused", zot.host())
      && app.data["status"]["digest"].as_str() != Some(digest.as_str())
  })
  .await;
  let resp = server
    .post_bearer_json("/webhook/web", &ci, json!({ "tag": "1" }))
    .await;
  assert_eq!(resp.status(), StatusCode::ACCEPTED);
  eventually("the first tag is deployed again", 120, async || {
    let app = cluster.app(NS, "web").await;
    app.data["status"]["digest"].as_str() == Some(digest.as_str())
  })
  .await;
  let resp = server
    .post_bearer_json("/webhook/web", &ci, json!({ "tag": "a/b" }))
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
  step("webhook tags deployed");

  // the deployed image is protected and in use
  let list = images(&server).await;
  let web = repo(&list, "web").unwrap();
  assert!(web["reservation"].is_null());
  let image = web["images"]
    .as_array()
    .unwrap()
    .iter()
    .find(|i| i["digest"] == digest)
    .unwrap();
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

  // a deleted app triggers the cleanup: unused images, repositories of deleted apps and
  // reservations without fresh images go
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
    repo(&list, "web").is_some_and(|r| r["images"].as_array().unwrap().len() == 1)
      && repo(&list, "stale").is_none()
  })
  .await;
  let list = images(&server).await;
  assert_eq!(repo(&list, "web").unwrap()["images"][0]["digest"], digest);
  assert!(
    !zot.pull("stale", "1"),
    "the reservation ended with its images"
  );
  assert!(zot.push(IMAGE, "stale", "1"), "the name is free again");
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
  assert!(repo(&images(&server).await, "web").is_none());

  // a deleted token no longer logs in
  assert!(zot.login("admin", &token));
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
