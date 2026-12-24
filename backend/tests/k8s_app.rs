//! End-to-end: an app created through the API runs in k3s and answers via HTTPS through Traefik
//! with a cert-manager certificate. Needs Docker and internet access for the images.
#[path = "support/cluster.rs"]
mod cluster;
mod common;

use cluster::{NS, Options, eventually, provider, step};
use common::{TestServer, prepare_env};
use reqwest::StatusCode;
use serde_json::{Value, json};

const HOST: &str = "whoami.test";

async fn env_page(cluster: &cluster::Cluster) -> String {
  match cluster.https(HOST, "/?env=true").await {
    Some((200, body)) => body,
    _ => String::new(),
  }
}

#[tokio::test]
async fn k8s_app_lifecycle() {
  prepare_env();
  let (cluster, keep) = cluster::start(Options {
    traefik: true,
    ..Default::default()
  })
  .await;
  let (server, _) = TestServer::with_admin(TestServer::boot(keep).await).await;

  tokio::join!(cluster.wait_traefik(), cluster.install_cert_manager());
  cluster
    .apply(provider(
      "IngressProvider",
      "traefik",
      json!({ "default": true, "traefik": {} }),
    ))
    .await;
  cluster
    .apply(provider(
      "CertProvider",
      "selfsigned",
      json!({ "default": true, "certManager": { "issuer": "selfsigned" } }),
    ))
    .await;

  // secret keys are checked before the app exists
  let resp = server
    .post(
      "/apps",
      json!({
        "name": "whoami",
        "spec": { "image": "traefik/whoami:v1.10.4" },
        "secrets": { "BAD KEY": "abc" },
      }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
  assert_eq!(
    server.get("/apps/whoami").await.status(),
    StatusCode::NOT_FOUND,
    "no app without its secrets"
  );

  let resp = server
    .post(
      "/apps",
      json!({
        "name": "whoami",
        "spec": {
          "image": "traefik/whoami:v1.10.4",
          "ports": [{ "name": "http", "port": 80 }],
          "hosts": [{ "host": HOST }],
          "env": { "MODE": "one" },
          "probes": { "readiness": { "path": "/health" } },
          "volumes": [{ "name": "data", "mountPath": "/data", "size": "64Mi" }],
          "files": [{ "path": "/etc/kuiper.txt", "content": "hello" }],
          "secrets": { "generate": [{ "key": "GENERATED" }] },
        },
        "secrets": { "TOKEN": "abc" },
      }),
    )
    .await;
  assert_eq!(
    resp.status(),
    StatusCode::OK,
    "{}",
    resp.text().await.unwrap()
  );

  let app = cluster.wait_ready(NS, "whoami").await;
  step("app ready");
  let status = &app.data["status"];
  assert_eq!(status["urls"], json!([format!("https://{HOST}")]));
  assert!(status["digest"].as_str().unwrap().starts_with("sha256:"));
  assert_eq!(status["history"][0]["reason"], "Created");

  // the deployment runs the pinned image
  let deploy = cluster
    .wait_for("apps/v1", "Deployment", Some(NS), "whoami")
    .await;
  let image = deploy.data["spec"]["template"]["spec"]["containers"][0]["image"].clone();
  assert!(
    image
      .as_str()
      .unwrap()
      .starts_with("traefik/whoami:v1.10.4@sha256:"),
    "{image}"
  );
  cluster
    .wait_for("v1", "PersistentVolumeClaim", Some(NS), "whoami-data")
    .await;
  cluster
    .wait_for(
      "cert-manager.io/v1",
      "Certificate",
      Some(NS),
      "whoami-selfsigned",
    )
    .await;

  // HTTPS through Traefik reaches the pod with config, inline and generated secrets
  eventually("the app answers via HTTPS", 120, async || {
    let page = env_page(&cluster).await;
    page.contains("MODE=one") && page.contains("TOKEN=abc") && page.contains("GENERATED=")
  })
  .await;
  let generated = cluster
    .secret_value(NS, "whoami-generated", "GENERATED")
    .await
    .unwrap();
  assert_eq!(generated.len(), 32);

  // the API lists the app with its pods
  let apps: Value = server.get("/apps").await.json().await.unwrap();
  assert_eq!(apps[0]["name"], "whoami");
  assert_eq!(apps[0]["ready"], true);
  let pods: Value = server.get("/apps/whoami/pods").await.json().await.unwrap();
  assert!(!pods.as_array().unwrap().is_empty());
  // the overview lists the first deploy
  let deploys: Value = server.get("/apps/deploys").await.json().await.unwrap();
  assert_eq!(deploys[0]["app"], "whoami");
  assert_eq!(deploys[0]["reason"], "Created");
  let details: Value = server.get("/apps/whoami").await.json().await.unwrap();
  assert_eq!(details["name"], "whoami");
  let keys: Value = server
    .get("/apps/whoami/secrets")
    .await
    .json()
    .await
    .unwrap();
  assert_eq!(keys["keys"], json!(["TOKEN"]));

  // editing the spec restarts the pods with the new config
  let mut spec = details["spec"].clone();
  spec["env"]["MODE"] = "two".into();
  let resp = server.put("/apps/whoami", json!({ "spec": spec })).await;
  assert_eq!(
    resp.status(),
    StatusCode::OK,
    "{}",
    resp.text().await.unwrap()
  );
  eventually("the new config is live", 180, async || {
    env_page(&cluster).await.contains("MODE=two")
  })
  .await;

  // the pods restarted once the initial secret was written
  let annotations = cluster
    .wait_for("kuiper.profidev.io/v1alpha1", "App", Some(NS), "whoami")
    .await
    .metadata
    .annotations
    .unwrap_or_default();
  assert!(
    annotations.contains_key("kuiper.profidev.io/restart-at"),
    "{annotations:?}"
  );
  let resp = server
    .put("/apps/whoami/secrets", json!({ "values": { "a/b": "x" } }))
    .await;
  assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

  // changed secret values restart the pods too, unchanged values are kept
  let resp = server
    .put(
      "/apps/whoami/secrets",
      json!({ "values": { "TOKEN": null, "OTHER": "x" } }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  eventually("the new secret is live", 180, async || {
    let page = env_page(&cluster).await;
    page.contains("OTHER=x") && page.contains("TOKEN=abc")
  })
  .await;
  assert_eq!(
    cluster
      .secret_value(NS, "whoami-generated", "GENERATED")
      .await
      .unwrap(),
    generated,
    "generated values never change"
  );

  // a generated key removed from the spec leaves the secret
  let mut spec = details["spec"].clone();
  spec["env"]["MODE"] = "two".into();
  spec["secrets"]["generate"] = json!([]);
  let resp = server.put("/apps/whoami", json!({ "spec": spec })).await;
  assert_eq!(resp.status(), StatusCode::OK);
  eventually("the removed generated key is gone", 60, async || {
    cluster
      .secret_value(NS, "whoami-generated", "GENERATED")
      .await
      .is_none()
  })
  .await;

  // deleting the app deletes everything it owns
  let resp = server.delete_empty("/apps/whoami").await;
  assert_eq!(resp.status(), StatusCode::OK);
  cluster
    .wait_gone("apps/v1", "Deployment", Some(NS), "whoami")
    .await;
  cluster
    .wait_gone("v1", "PersistentVolumeClaim", Some(NS), "whoami-data")
    .await;
  step("deleted");
}
