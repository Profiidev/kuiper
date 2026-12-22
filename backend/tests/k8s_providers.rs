//! End-to-end: every provider renders its objects into a real API server. The third-party
//! operators are not installed, only their CRDs; the test stands in for them by setting status
//! and creating the secrets they would write. Also covers access control of the app API.
#[path = "support/cluster.rs"]
mod cluster;
mod common;

use cluster::{Cluster, app_object, eventually, provider};
use common::{TestServer, prepare_env};
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

const NS: &str = "web";

fn ready() -> Value {
  json!({ "conditions": [{
    "type": "Ready",
    "status": "True",
    "reason": "Test",
    "message": "",
    "lastTransitionTime": "2026-01-01T00:00:00Z",
  }]})
}

async fn providers(cluster: &Cluster) {
  let providers = [
    (
      "IngressProvider",
      "traefik",
      json!({ "default": true, "traefik": { "ingressClass": "traefik", "entrypoints": ["websecure"] } }),
    ),
    (
      "CertProvider",
      "cloudflare",
      json!({ "default": true, "existingSecret": { "secretName": "cf-origin", "clientAuthCaSecret": "cf-ca" } }),
    ),
    (
      "CertProvider",
      "other",
      json!({ "existingSecret": { "secretName": "other-cert" } }),
    ),
    (
      "CertProvider",
      "letsencrypt",
      json!({ "certManager": { "issuer": "prod" } }),
    ),
    (
      "DnsProvider",
      "cloudflare",
      json!({ "default": true, "externalDns": { "target": "cluster.example.com", "cloudflareProxied": true } }),
    ),
    (
      "DatabaseProvider",
      "postgres",
      json!({ "default": true, "dbOperator": { "instance": "postgres" } }),
    ),
    (
      "StorageProvider",
      "garage",
      json!({ "default": true, "garage": { "cluster": "garage", "clusterNamespace": "garage" } }),
    ),
    (
      "SecretProvider",
      "vault",
      json!({ "default": true, "externalSecrets": { "store": "vault" } }),
    ),
    (
      "OidcProvider",
      "positron",
      json!({ "default": true, "positron": { "issuerUrl": "https://sso.example.com/api/oauth" } }),
    ),
    (
      "NetworkPolicyProvider",
      "cilium",
      json!({ "default": true, "cilium": { "egressPorts": [443] } }),
    ),
  ];
  for (kind, name, spec) in providers {
    cluster.apply(provider(kind, name, spec)).await;
  }
}

fn namespace(name: &str) -> Value {
  json!({ "apiVersion": "v1", "kind": "Namespace", "metadata": { "name": name } })
}

#[tokio::test]
async fn k8s_providers_render_and_switch() {
  prepare_env();
  let (cluster, keep) = cluster::start(false).await;
  let (server, admin) = TestServer::with_admin(TestServer::boot(keep).await).await;

  for file in [
    "positron.yaml",
    "cilium.yaml",
    "db-operator.yaml",
    "garage.yaml",
    "external-secrets.yaml",
  ] {
    cluster.apply_crds(file).await;
  }
  // Traefik brings the Middleware and TLSOption CRDs
  cluster.wait_traefik().await;
  cluster.apply(namespace(NS)).await;
  cluster.apply(namespace("garage")).await;
  providers(&cluster).await;

  // providers report whether the CRDs they need exist
  eventually("all providers are reconciled", 120, async || {
    let list: Value = server.get("/apps/providers").await.json().await.unwrap();
    let list = list.as_array().cloned().unwrap_or_default();
    list.len() == 10 && list.iter().all(|p| p["reason"] != "Pending")
  })
  .await;
  let list: Value = server.get("/apps/providers").await.json().await.unwrap();
  for p in list.as_array().unwrap() {
    let expected = if p["name"] == "letsencrypt" {
      "MissingCrd"
    } else {
      "Available"
    };
    assert_eq!(p["reason"], expected, "{p}");
  }

  cluster
    .apply(app_object(
      NS,
      "web",
      json!({
        "image": "traefik/whoami:v1.10.4",
        "ports": [{ "name": "http", "port": 80 }],
        "hosts": [{ "host": "web.example.com" }],
        "database": {},
        "storage": {},
        "oidc": { "groups": ["Web"], "forwardAuth": true },
        "network": { "egressPorts": [587] },
        "secrets": { "external": [{ "key": "apps/web" }] },
        "access": { "users": [admin] },
      }),
    ))
    .await;

  let db = cluster
    .wait_for("kinda.rocks/v1beta1", "Database", Some(NS), "web")
    .await;
  assert_eq!(db.data["spec"]["instance"], "postgres");
  assert_eq!(
    db.data["spec"]["credentials"]["templates"][0]["name"],
    "DATABASE_URL"
  );

  let key = cluster
    .wait_for(
      "garage.rajsingh.info/v1beta1",
      "GarageKey",
      Some(NS),
      "web-s3",
    )
    .await;
  assert_eq!(
    key.data["spec"]["bucketPermissions"][0]["bucketRef"]["name"],
    "kuiper-web-web"
  );
  cluster
    .wait_for(
      "garage.rajsingh.info/v1beta1",
      "GarageBucket",
      Some("garage"),
      "kuiper-web-web",
    )
    .await;
  cluster
    .wait_for(
      "garage.rajsingh.info/v1beta1",
      "GarageReferenceGrant",
      Some("garage"),
      "kuiper-web-web",
    )
    .await;

  let client = cluster
    .wait_for(
      "positron.profidev.io/v1alpha1",
      "OAuthClient",
      Some(NS),
      "web",
    )
    .await;
  assert_eq!(
    client.data["spec"]["redirectUri"],
    "https://web.example.com/oidc/callback"
  );
  cluster
    .wait_for(
      "positron.profidev.io/v1alpha1",
      "OAuthClientAccess",
      Some(NS),
      "web-web",
    )
    .await;
  cluster
    .wait_for("traefik.io/v1alpha1", "Middleware", Some(NS), "web-oidc")
    .await;
  cluster
    .wait_for("traefik.io/v1alpha1", "TLSOption", Some(NS), "web-cf-ca")
    .await;
  cluster
    .wait_for(
      "external-secrets.io/v1",
      "ExternalSecret",
      Some(NS),
      "web-ext-0",
    )
    .await;

  let policy = cluster
    .wait_for(
      "cilium.io/v2",
      "CiliumNetworkPolicy",
      Some(NS),
      "web-egress",
    )
    .await;
  let ports = &policy.data["spec"]["egress"][0]["toPorts"][0]["ports"];
  assert_eq!(ports.as_array().unwrap().len(), 2);

  let ingress = cluster
    .wait_for(
      "networking.k8s.io/v1",
      "Ingress",
      Some(NS),
      "web-web-example-com",
    )
    .await;
  let annotations = ingress.metadata.annotations.clone().unwrap();
  assert_eq!(
    annotations["traefik.ingress.kubernetes.io/router.middlewares"],
    "web-web-oidc@kubernetescrd"
  );
  assert_eq!(
    annotations["traefik.ingress.kubernetes.io/router.tls.options"],
    "web-web-cf-ca@kubernetescrd"
  );
  assert_eq!(
    annotations["external-dns.kubernetes.io/hostname"],
    "web.example.com"
  );
  assert_eq!(
    annotations["external-dns.kubernetes.io/cloudflare-proxied"],
    "true"
  );
  assert_eq!(ingress.data["spec"]["tls"][0]["secretName"], "cf-origin");

  // the app waits for the operators
  cluster
    .wait_condition(NS, "web", "Database", "False", 60)
    .await;

  // stand in for the operators
  let v1 = "garage.rajsingh.info/v1beta1";
  cluster
    .set_status(
      "kinda.rocks/v1beta1",
      "Database",
      Some(NS),
      "web",
      json!({
        "status": true, "database": "web-web", "engine": "postgres", "user": "web-web",
      }),
    )
    .await;
  cluster
    .set_status(v1, "GarageKey", Some(NS), "web-s3", ready())
    .await;
  cluster
    .set_status(
      v1,
      "GarageBucket",
      Some("garage"),
      "kuiper-web-web",
      ready(),
    )
    .await;
  cluster
    .set_status(
      "external-secrets.io/v1",
      "ExternalSecret",
      Some(NS),
      "web-ext-0",
      ready(),
    )
    .await;
  cluster
    .set_status(
      "positron.profidev.io/v1alpha1",
      "OAuthClient",
      Some(NS),
      "web",
      ready(),
    )
    .await;
  cluster
    .secret(NS, "web-db", json!({ "DATABASE_URL": "postgresql://x" }))
    .await;
  cluster
    .secret(
      NS,
      "web-s3",
      json!({ "S3_ACCESS_KEY": "a", "S3_SECRET_KEY": "b" }),
    )
    .await;
  cluster
    .secret(NS, "web-ext-0", json!({ "FROM_VAULT": "v" }))
    .await;
  cluster
    .secret(
      NS,
      "web-oidc",
      json!({ "OIDC_CLIENT_ID": "id", "OIDC_CLIENT_SECRET": "s", "cookie-secret": "c" }),
    )
    .await;

  let app = cluster.wait_ready(NS, "web").await;
  let types: Vec<&str> = app.data["status"]["conditions"]
    .as_array()
    .unwrap()
    .iter()
    .map(|c| c["type"].as_str().unwrap())
    .collect();
  for t in [
    "Image",
    "Deployment",
    "Database",
    "Storage",
    "Secrets",
    "Oidc",
    "Ready",
  ] {
    assert!(types.contains(&t), "{t} missing in {types:?}");
  }
  assert_eq!(
    app.data["status"]["urls"],
    json!(["https://web.example.com"])
  );

  // switching the cert provider re-renders the Ingress and prunes the TLSOption
  let mut spec = app.data["spec"].clone();
  spec["hosts"][0]["cert"] = "other".into();
  spec.as_object_mut().unwrap().remove("storage");
  cluster.apply(app_object(NS, "web", spec)).await;
  eventually("the Ingress uses the other certificate", 60, async || {
    let ingress = cluster
      .get(
        "networking.k8s.io/v1",
        "Ingress",
        Some(NS),
        "web-web-example-com",
      )
      .await;
    ingress.is_some_and(|i| i.data["spec"]["tls"][0]["secretName"] == "other-cert")
  })
  .await;
  cluster
    .wait_gone("traefik.io/v1alpha1", "TLSOption", Some(NS), "web-cf-ca")
    .await;
  // without storage the key and the bucket in the other namespace go away
  cluster.wait_gone(v1, "GarageKey", Some(NS), "web-s3").await;
  cluster
    .wait_gone(v1, "GarageBucket", Some("garage"), "kuiper-web-web")
    .await;
  cluster
    .wait_gone(v1, "GarageReferenceGrant", Some("garage"), "kuiper-web-web")
    .await;

  // a claim of a missing provider is pending
  let app = cluster.app(NS, "web").await;
  let mut spec = app.data["spec"].clone();
  spec["database"] = json!({ "provider": "nope" });
  cluster.apply(app_object(NS, "web", spec)).await;
  let app = cluster
    .wait_condition(NS, "web", "Ready", "False", 60)
    .await;
  let ready = app.data["status"]["conditions"]
    .as_array()
    .unwrap()
    .iter()
    .find(|c| c["type"] == "Ready")
    .unwrap()
    .clone();
  assert_eq!(ready["reason"], "Pending", "{ready}");

  access(&server, &cluster).await;

  // deleting the app removes its objects but keeps the namespace Kuiper did not create
  cluster
    .api(&format!("{}/v1alpha1", cluster::GROUP), "App", Some(NS))
    .await
    .delete("web", &Default::default())
    .await
    .unwrap();
  cluster
    .wait_gone(
      &format!("{}/v1alpha1", cluster::GROUP),
      "App",
      Some(NS),
      "web",
    )
    .await;
  assert!(cluster.get("v1", "Namespace", None, NS).await.is_some());
}

/// A member with `app:create` sees only their own apps and namespaces.
async fn access(server: &TestServer, cluster: &Cluster) {
  let password = server.encrypt_password("memberpass1").await;
  let resp = server
    .post(
      "/user/management",
      json!({ "name": "Member", "email": "member@example.com", "password": password }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  let created: Value = resp.json().await.unwrap();
  let member = created["uuid"]
    .as_str()
    .map(|u| Uuid::parse_str(u).unwrap());
  let resp = server.post("/group", json!({ "name": "Creators" })).await;
  let group: Value = resp.json().await.unwrap();
  let users: Vec<Uuid> = member.into_iter().collect();
  let resp = server
    .put(
      "/group",
      json!({ "uuid": group["uuid"], "name": "Creators", "permissions": ["app:create"], "users": users }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);

  server.clear_cookies();
  let resp = server.login("member@example.com", "memberpass1").await;
  assert_eq!(resp.status(), StatusCode::OK);

  let apps: Value = server.get("/apps").await.json().await.unwrap();
  assert_eq!(apps, json!([]));
  assert_eq!(
    server.get("/apps/web/web").await.status(),
    StatusCode::NOT_FOUND
  );
  assert_eq!(
    server.get("/apps/providers").await.status(),
    StatusCode::FORBIDDEN
  );
  assert_eq!(
    server.get("/apps/namespaces").await.status(),
    StatusCode::FORBIDDEN
  );

  let spec = json!({ "image": "traefik/whoami:v1.10.4" });
  let resp = server
    .post(
      "/apps",
      json!({ "namespace": NS, "name": "mine", "spec": spec }),
    )
    .await;
  assert_eq!(
    resp.status(),
    StatusCode::FORBIDDEN,
    "members can not use foreign namespaces"
  );

  let resp = server
    .post(
      "/apps",
      json!({ "namespace": "mine", "name": "mine", "create_namespace": true, "spec": spec }),
    )
    .await;
  assert_eq!(
    resp.status(),
    StatusCode::OK,
    "{}",
    resp.text().await.unwrap()
  );
  let apps: Value = server.get("/apps").await.json().await.unwrap();
  assert_eq!(apps[0]["name"], "mine");

  // a second app in the member's own namespace is allowed
  let resp = server
    .post(
      "/apps",
      json!({ "namespace": "mine", "name": "second", "spec": spec }),
    )
    .await;
  assert_eq!(
    resp.status(),
    StatusCode::OK,
    "{}",
    resp.text().await.unwrap()
  );

  // members can not remove themselves from an app
  let resp = server
    .put(
      "/apps/mine/mine",
      json!({ "spec": { "image": "traefik/whoami:v1.10.4", "access": { "users": [] } } }),
    )
    .await;
  assert_eq!(resp.status(), StatusCode::OK);
  let app = cluster.app("mine", "mine").await;
  assert_eq!(
    app.data["spec"]["access"]["users"]
      .as_array()
      .unwrap()
      .len(),
    1
  );

  // the webhook rejects wrong tokens
  let resp = server.post_bearer("/webhook/mine/mine", "wrong").await;
  assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
  let resp = server.post_bearer("/webhook/mine/nope", "wrong").await;
  assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}
