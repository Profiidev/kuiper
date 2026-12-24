//! A throwaway k3s cluster with an agent and its bundled Traefik (testcontainers, needs Docker),
//! plus helpers to drive it. The backend under test runs on the host and talks to the cluster
//! through `KUBECONFIG`.
#![allow(dead_code)]

use std::{
  any::Any,
  collections::HashMap,
  net::{IpAddr, SocketAddr},
  path::PathBuf,
  time::Duration,
};

use k8s_openapi::api::{apps::v1::Deployment, core::v1::Secret};
use kube::{
  Api, Client, ResourceExt,
  api::{ApiResource, DynamicObject, GroupVersionKind, Patch, PatchParams},
  discovery::{ApiCapabilities, Scope, pinned_kind},
};
use serde_json::{Value, json};
use testcontainers_modules::{
  k3s::{K3s, KUBE_SECURE_PORT},
  testcontainers::{
    GenericImage, ImageExt,
    core::{CgroupnsMode, ContainerPort, ExecCommand, WaitFor},
    runners::AsyncRunner,
  },
};
use tokio::time::sleep;
use uuid::Uuid;

pub const GROUP: &str = "kuiper.profidev.io";
/// The namespace of all apps.
pub const NS: &str = "apps";

static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Logs the time since the start of the test, to find slow steps with `--no-capture`.
pub fn step(what: &str) {
  let start = START.get_or_init(std::time::Instant::now);
  eprintln!("[{:>6.1}s] {what}", start.elapsed().as_secs_f32());
}

/// What a test needs besides k3s.
#[derive(Default)]
pub struct Options {
  /// A plain HTTP registry the cluster pulls from.
  pub registry: bool,
  /// The Traefik k3s bundles, to serve apps via HTTPS.
  pub traefik: bool,
}
const CERT_MANAGER: &str =
  "https://github.com/cert-manager/cert-manager/releases/download/v1.22.0/cert-manager.yaml";

pub struct Cluster {
  pub client: Client,
  /// Bridge IP of the k3s container, Traefik listens on 80 and 443 there.
  pub ip: IpAddr,
  /// `host:port` of the registry, reachable from the host and from the cluster.
  pub registry: Option<String>,
  /// `localhost:port` of the registry for pushes from the host.
  pub registry_push: Option<String>,
}

/// Containers that must live as long as the test.
pub type Keep = Vec<Box<dyn Any + Send + Sync>>;

/// Starts k3s (and optionally a plain HTTP registry), applies the Kuiper CRDs and points the
/// environment of the backend at the cluster.
pub async fn start(options: Options) -> (Cluster, Keep) {
  step("start");
  let mut keep: Keep = Vec::new();

  let mut registry = None;
  let mut registry_push = None;
  if options.registry {
    let container = GenericImage::new("registry", "3")
      .with_exposed_port(ContainerPort::Tcp(5000))
      .with_wait_for(WaitFor::message_on_either_std("listening on"))
      .start()
      .await
      .expect("start registry");
    let ip = container.get_bridge_ip_address().await.unwrap();
    registry = Some(format!("{ip}:5000"));
    let port = container.get_host_port_ipv4(5000).await.unwrap();
    registry_push = Some(format!("localhost:{port}"));
    keep.push(Box::new(container));
    step("registry started");
  }

  // the snapshotter of the module; components a test does not need are left out
  let mut disable = vec!["metrics-server"];
  if !options.traefik {
    // servicelb only exposes Traefik on the node
    disable.extend(["traefik", "servicelb"]);
  }
  let mut k3s = K3s::default()
    .with_tag("v1.34.1-k3s1")
    .with_privileged(true)
    .with_cgroupns_mode(CgroupnsMode::Host)
    .with_cmd([
      "server".to_string(),
      "--snapshotter=native".to_string(),
      format!("--disable={}", disable.join(",")),
    ]);
  if let Some(registry) = &registry {
    let config =
      format!("mirrors:\n  \"{registry}\":\n    endpoint:\n      - \"http://{registry}\"\n");
    k3s = k3s.with_copy_to("/etc/rancher/k3s/registries.yaml", config.into_bytes());
  }
  let container = k3s.start().await.expect("start k3s");
  step("k3s started");
  let mut kubeconfig = container
    .exec(ExecCommand::new(["cat", "/etc/rancher/k3s/k3s.yaml"]))
    .await
    .expect("read kubeconfig");
  let kubeconfig = String::from_utf8(kubeconfig.stdout_to_vec().await.unwrap()).unwrap();
  let port = container
    .get_host_port_ipv4(KUBE_SECURE_PORT)
    .await
    .unwrap();
  let ip = container.get_bridge_ip_address().await.unwrap();
  keep.push(Box::new(container));

  let path = std::env::temp_dir().join(format!("kuiper-kubeconfig-{}", Uuid::new_v4()));
  std::fs::write(
    &path,
    kubeconfig.replace("127.0.0.1:6443", &format!("127.0.0.1:{port}")),
  )
  .unwrap();
  unsafe {
    std::env::set_var("KUBECONFIG", &path);
    std::env::set_var("K8S_DISABLED", "false");
    std::env::set_var("INSECURE_REGISTRIES", registry.clone().unwrap_or_default());
    std::env::set_var("APPS_NAMESPACE", NS);
  }

  rustls::crypto::aws_lc_rs::default_provider()
    .install_default()
    .ok();
  // nextest sets the variable if the tests run from an archive. Crates other than the backend
  // (the CLI e2e test) have no backend binary and apply the CRDs in-process.
  let bin = std::env::var("NEXTEST_BIN_EXE_backend")
    .ok()
    .or(option_env!("CARGO_BIN_EXE_backend").map(String::from));
  match bin {
    Some(bin) => {
      let status = std::process::Command::new(bin)
        .args(["crds", "--apply"])
        .status()
        .expect("run crds command");
      assert!(status.success(), "crds --apply failed");
    }
    None => backend::k8s::crds(true)
      .await
      .unwrap_or_else(|e| panic!("crds --apply failed: {}", e.error)),
  }
  let client = Client::try_default().await.unwrap();
  let cluster = Cluster {
    client,
    ip,
    registry,
    registry_push,
  };
  cluster
    .apply(json!({ "apiVersion": "v1", "kind": "Namespace", "metadata": { "name": NS } }))
    .await;
  step("CRDs applied");
  (cluster, keep)
}

pub async fn eventually(what: &str, seconds: u64, check: impl AsyncFn() -> bool) {
  for _ in 0..seconds * 2 {
    if check().await {
      return;
    }
    sleep(Duration::from_millis(500)).await;
  }
  panic!("timed out after {seconds}s waiting until {what}");
}

fn gvk(api_version: &str, kind: &str) -> GroupVersionKind {
  let (group, version) = api_version.rsplit_once('/').unwrap_or(("", api_version));
  GroupVersionKind::gvk(group, version, kind)
}

impl Cluster {
  async fn resource(&self, api_version: &str, kind: &str) -> (ApiResource, ApiCapabilities) {
    let gvk = gvk(api_version, kind);
    for _ in 0..60 {
      if let Ok(found) = pinned_kind(&self.client, &gvk).await {
        return found;
      }
      // a CRD that was just created takes a moment to be served
      sleep(Duration::from_secs(1)).await;
    }
    panic!("{api_version} {kind} is not served");
  }

  pub async fn api(
    &self,
    api_version: &str,
    kind: &str,
    namespace: Option<&str>,
  ) -> Api<DynamicObject> {
    let (resource, caps) = self.resource(api_version, kind).await;
    match (caps.scope, namespace) {
      (Scope::Namespaced, Some(ns)) => Api::namespaced_with(self.client.clone(), ns, &resource),
      (Scope::Namespaced, None) => Api::default_namespaced_with(self.client.clone(), &resource),
      (Scope::Cluster, _) => Api::all_with(self.client.clone(), &resource),
    }
  }

  pub async fn try_apply(&self, object: &Value) -> kube::Result<DynamicObject> {
    let api = self
      .api(
        object["apiVersion"].as_str().unwrap(),
        object["kind"].as_str().unwrap(),
        object["metadata"]["namespace"].as_str(),
      )
      .await;
    let name = object["metadata"]["name"].as_str().unwrap();
    api
      .patch(
        name,
        &PatchParams::apply("test").force(),
        &Patch::Apply(object),
      )
      .await
  }

  pub async fn apply(&self, object: Value) -> DynamicObject {
    self.try_apply(&object).await.unwrap()
  }

  /// Applies every document of a multi-document manifest.
  pub async fn apply_yaml(&self, yaml: &str) {
    let docs: Vec<Value> = serde_saphyr::from_multiple(yaml).expect("parse manifest");
    let mut apis: HashMap<(String, String, Option<String>), Api<DynamicObject>> = HashMap::new();
    for doc in docs.into_iter().filter(|d| d.is_object()) {
      let key = (
        doc["apiVersion"].as_str().unwrap().to_string(),
        doc["kind"].as_str().unwrap().to_string(),
        doc["metadata"]["namespace"].as_str().map(Into::into),
      );
      if !apis.contains_key(&key) {
        let api = self.api(&key.0, &key.1, key.2.as_deref()).await;
        apis.insert(key.clone(), api);
      }
      let name = doc["metadata"]["name"].as_str().unwrap();
      apis[&key]
        .patch(
          name,
          &PatchParams::apply("test").force(),
          &Patch::Apply(&doc),
        )
        .await
        .unwrap_or_else(|e| panic!("apply {} {name}: {e}", key.1));
    }
  }

  /// Applies a vendored manifest of `tests/crds`.
  pub async fn apply_crds(&self, file: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
      .join("tests/crds")
      .join(file);
    self
      .apply_yaml(&std::fs::read_to_string(path).unwrap())
      .await;
  }

  pub async fn get(
    &self,
    api_version: &str,
    kind: &str,
    namespace: Option<&str>,
    name: &str,
  ) -> Option<DynamicObject> {
    self
      .api(api_version, kind, namespace)
      .await
      .get_opt(name)
      .await
      .unwrap()
  }

  /// Waits until the object exists and returns it.
  pub async fn wait_for(
    &self,
    api_version: &str,
    kind: &str,
    namespace: Option<&str>,
    name: &str,
  ) -> DynamicObject {
    let api = self.api(api_version, kind, namespace).await;
    for _ in 0..240 {
      if let Some(object) = api.get_opt(name).await.unwrap() {
        return object;
      }
      sleep(Duration::from_millis(500)).await;
    }
    panic!("{kind} {name} was not created");
  }

  pub async fn wait_gone(
    &self,
    api_version: &str,
    kind: &str,
    namespace: Option<&str>,
    name: &str,
  ) {
    let api = self.api(api_version, kind, namespace).await;
    eventually(&format!("{kind} {name} is gone"), 180, async || {
      api.get_opt(name).await.unwrap().is_none()
    })
    .await;
  }

  /// Sets the status of an object, standing in for an operator that is not installed.
  pub async fn set_status(
    &self,
    api_version: &str,
    kind: &str,
    namespace: Option<&str>,
    name: &str,
    status: Value,
  ) {
    let api = self.api(api_version, kind, namespace).await;
    api
      .patch_status(
        name,
        &PatchParams::default(),
        &Patch::Merge(json!({ "status": status })),
      )
      .await
      .unwrap();
  }

  pub async fn secret(&self, namespace: &str, name: &str, values: Value) {
    self
      .apply(json!({
        "apiVersion": "v1",
        "kind": "Secret",
        "metadata": { "name": name, "namespace": namespace },
        "stringData": values,
      }))
      .await;
  }

  pub async fn secret_value(&self, namespace: &str, name: &str, key: &str) -> Option<String> {
    let api: Api<Secret> = Api::namespaced(self.client.clone(), namespace);
    let secret = api.get_opt(name).await.unwrap()?;
    let value = secret.data?.remove(key)?;
    Some(String::from_utf8(value.0).unwrap())
  }

  pub async fn app(&self, namespace: &str, name: &str) -> DynamicObject {
    self
      .get(&format!("{GROUP}/v1alpha1"), "App", Some(namespace), name)
      .await
      .unwrap_or_else(|| panic!("App {namespace}/{name} does not exist"))
  }

  /// Waits until the condition of the app has the status and returns the app.
  pub async fn wait_condition(
    &self,
    namespace: &str,
    name: &str,
    type_: &str,
    status: &str,
    seconds: u64,
  ) -> DynamicObject {
    let mut last = Value::Null;
    for _ in 0..seconds * 2 {
      let app = self.app(namespace, name).await;
      let conditions = app.data["status"]["conditions"].clone();
      let found = conditions
        .as_array()
        .into_iter()
        .flatten()
        .any(|c| c["type"] == type_ && c["status"] == status);
      if found && app.data["status"]["observedGeneration"].as_i64() == app.metadata.generation {
        return app;
      }
      last = app.data["status"].clone();
      sleep(Duration::from_millis(500)).await;
    }
    panic!("App {namespace}/{name} did not get {type_}={status}: {last:#}");
  }

  pub async fn wait_ready(&self, namespace: &str, name: &str) -> DynamicObject {
    self
      .wait_condition(namespace, name, "Ready", "True", 300)
      .await
  }

  pub async fn wait_deployment(&self, namespace: &str, name: &str) {
    let api: Api<Deployment> = Api::namespaced(self.client.clone(), namespace);
    eventually(
      &format!("Deployment {namespace}/{name} is available"),
      300,
      async || {
        api
          .get_opt(name)
          .await
          .ok()
          .flatten()
          .and_then(|d| d.status)
          .and_then(|s| s.available_replicas)
          .unwrap_or(0)
          > 0
      },
    )
    .await;
  }

  /// Installs cert-manager with a self-signed ClusterIssuer called `selfsigned`.
  pub async fn install_cert_manager(&self) {
    let manifest = reqwest::get(CERT_MANAGER)
      .await
      .unwrap()
      .error_for_status()
      .unwrap()
      .text()
      .await
      .unwrap();
    step("cert-manager downloaded");
    self.apply_yaml(&manifest).await;
    step("cert-manager applied");
    for deployment in [
      "cert-manager",
      "cert-manager-webhook",
      "cert-manager-cainjector",
    ] {
      self.wait_deployment("cert-manager", deployment).await;
    }
    step("cert-manager running");
    let issuer = json!({
      "apiVersion": "cert-manager.io/v1",
      "kind": "ClusterIssuer",
      "metadata": { "name": "selfsigned" },
      "spec": { "selfSigned": {} },
    });
    // the webhook rejects requests until its own certificate is injected
    eventually(
      "the cert-manager webhook accepts issuers",
      180,
      async || self.try_apply(&issuer).await.is_ok(),
    )
    .await;
  }

  pub async fn wait_traefik(&self) {
    self.wait_deployment("kube-system", "traefik").await;
    step("traefik running");
  }

  /// HTTPS request to Traefik for the host, accepting the self-signed certificate.
  pub async fn https(&self, host: &str, path: &str) -> Option<(u16, String)> {
    let client = reqwest::Client::builder()
      .danger_accept_invalid_certs(true)
      .resolve(host, SocketAddr::new(self.ip, 443))
      .timeout(Duration::from_secs(10))
      .build()
      .unwrap();
    let resp = client
      .get(format!("https://{host}{path}"))
      .send()
      .await
      .ok()?;
    let status = resp.status().as_u16();
    Some((status, resp.text().await.unwrap_or_default()))
  }

  /// Copies an image to the test registry and returns its reference as the cluster sees it.
  pub async fn push_image(&self, source: &str, name: &str, tag: &str) -> String {
    let push = self
      .registry_push
      .as_ref()
      .expect("cluster has no registry");
    let local = format!("{push}/{name}:{tag}");
    // the docker daemon only pushes to localhost via plain HTTP
    for args in [
      vec!["pull", "--quiet", source],
      vec!["tag", source, &local],
      vec!["push", "--quiet", &local],
    ] {
      let status = std::process::Command::new("docker")
        .args(&args)
        .status()
        .expect("run docker");
      assert!(status.success(), "docker {args:?}");
    }
    format!("{}/{name}:{tag}", self.registry.as_ref().unwrap())
  }
}

pub fn app_object(namespace: &str, name: &str, spec: Value) -> Value {
  json!({
    "apiVersion": format!("{GROUP}/v1alpha1"),
    "kind": "App",
    "metadata": { "name": name, "namespace": namespace },
    "spec": spec,
  })
}

pub fn provider(kind: &str, name: &str, spec: Value) -> Value {
  json!({
    "apiVersion": format!("{GROUP}/v1alpha1"),
    "kind": kind,
    "metadata": { "name": name },
    "spec": spec,
  })
}

/// Name of an object, for assertions.
pub fn name_of(object: &DynamicObject) -> String {
  object.name_any()
}

/// The built-in registry of a test: Zot with filesystem storage, reached from the host only.
/// The cluster can not pull from it, so tests check the pull login from the host.
pub struct Zot {
  /// Port of Zot on the host, the registry host is `localhost:<port>`.
  pub port: u16,
  pub key_file: PathBuf,
  /// `docker --config` directory, so logins stay out of the user's docker config.
  pub docker_config: PathBuf,
}

impl Zot {
  /// Points the backend at a registry on a free port. Call before the backend boots.
  pub fn prepare() -> Zot {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
      .unwrap()
      .local_addr()
      .unwrap()
      .port();
    let dir = std::env::temp_dir().join(format!("kuiper-zot-{}", Uuid::new_v4()));
    std::fs::create_dir_all(dir.join("docker")).unwrap();
    let key_file = dir.join("public.pem");
    unsafe {
      std::env::set_var("REGISTRY_HOST", format!("localhost:{port}"));
      std::env::set_var("REGISTRY_URL", format!("http://localhost:{port}"));
      std::env::set_var("REGISTRY_KEY_FILE", &key_file);
    }
    Zot {
      port,
      key_file,
      docker_config: dir.join("docker"),
    }
  }

  pub fn host(&self) -> String {
    format!("localhost:{}", self.port)
  }

  /// Starts Zot with the key the backend wrote. Keep the container for the test.
  pub async fn start(&self, backend_port: u16) -> Box<dyn Any + Send + Sync> {
    let config = json!({
      "distSpecVersion": "1.1.1",
      "storage": { "rootDirectory": "/var/lib/registry", "dedupe": false, "gc": true },
      "http": {
        "address": "0.0.0.0",
        "port": "5000",
        // docker pushes docker manifests, not only OCI ones
        "compat": ["docker2s2"],
        "auth": { "bearer": {
          // the docker daemon on the host fetches the tokens
          "realm": format!("http://localhost:{backend_port}/api/registry/token"),
          "service": "kuiper-registry",
          "cert": "/etc/zot/key/public.pem",
          "issuer": "kuiper"
        } }
      },
      "log": { "level": "warn" }
    });
    let container = GenericImage::new("ghcr.io/project-zot/zot-minimal", "v2.1.24")
      .with_mapped_port(self.port, ContainerPort::Tcp(5000))
      .with_copy_to("/etc/zot/config.json", config.to_string().into_bytes())
      .with_copy_to(
        "/etc/zot/key/public.pem",
        std::fs::read(&self.key_file).unwrap(),
      )
      .start()
      .await
      .expect("start zot");
    let client = reqwest::Client::new();
    for _ in 0..120 {
      let res = client
        .get(format!("http://localhost:{}/v2/", self.port))
        .send()
        .await;
      if res.is_ok_and(|r| r.status() == reqwest::StatusCode::UNAUTHORIZED) {
        step("zot started");
        return Box::new(container);
      }
      sleep(Duration::from_millis(500)).await;
    }
    panic!("zot did not start");
  }

  /// Runs docker with the test's own config, true if it succeeded.
  pub fn docker(&self, args: &[&str], stdin: Option<&str>) -> bool {
    use std::io::Write;
    let mut child = std::process::Command::new("docker")
      .arg("--config")
      .arg(&self.docker_config)
      .args(args)
      .stdin(std::process::Stdio::piped())
      .spawn()
      .expect("run docker");
    if let Some(input) = stdin {
      child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    }
    drop(child.stdin.take());
    child.wait().unwrap().success()
  }

  pub fn login(&self, user: &str, password: &str) -> bool {
    self.docker(
      &["login", &self.host(), "-u", user, "--password-stdin"],
      Some(password),
    )
  }

  /// Copies `source` to `<repo>:<tag>` of the registry, true if the push was allowed.
  pub fn push(&self, source: &str, repo: &str, tag: &str) -> bool {
    let target = format!("{}/{repo}:{tag}", self.host());
    assert!(
      self.docker(&["pull", "--quiet", source], None),
      "pull {source}"
    );
    assert!(self.docker(&["tag", source, &target], None));
    // only the local platform, the others are not pulled
    let platform = format!("linux/{}", docker_arch());
    self.docker(&["push", "--quiet", "--platform", &platform, &target], None)
  }

  /// Pulls `<repo>:<tag>` from the registry, true if it was allowed.
  pub fn pull(&self, repo: &str, tag: &str) -> bool {
    let image = format!("{}/{repo}:{tag}", self.host());
    // a cached image would pull without asking the registry
    self.docker(&["rmi", "--force", &image], None);
    self.docker(&["pull", "--quiet", &image], None)
  }
}

/// The architecture of the docker daemon in Go's naming, e.g. `amd64`.
fn docker_arch() -> &'static str {
  match std::env::consts::ARCH {
    "aarch64" => "arm64",
    _ => "amd64",
  }
}
