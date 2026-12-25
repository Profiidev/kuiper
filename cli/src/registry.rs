//! Asks the registry of an image whether anyone may pull it, like the cluster would.
use oci_client::{
  Client, Reference,
  client::{ClientConfig, ClientProtocol, linux_amd64_resolver},
  secrets::RegistryAuth,
};
use serde_json::Value;

/// The TCP ports of an `ExposedPorts` map like `{"80/tcp": {}}`, lowest first.
pub fn ports(exposed: &Value) -> Vec<u16> {
  let mut ports: Vec<u16> = exposed
    .as_object()
    .into_iter()
    .flat_map(|map| map.keys())
    .filter_map(|key| match key.split_once('/') {
      Some((port, "tcp")) => port.parse().ok(),
      None => key.parse().ok(),
      _ => None,
    })
    .collect();
  ports.sort_unstable();
  ports
}

/// Whether both references name the same repository, e.g. `nginx` and `docker.io/library/nginx`.
pub fn same_repository(a: &str, b: &str) -> bool {
  match (a.parse::<Reference>(), b.parse::<Reference>()) {
    (Ok(a), Ok(b)) => {
      (a.resolve_registry(), a.repository()) == (b.resolve_registry(), b.repository())
    }
    _ => false,
  }
}

pub struct Lookup {
  client: Client,
  /// Registry that stands in for Docker Hub, for tests.
  hub: Option<String>,
}

impl Default for Lookup {
  fn default() -> Self {
    Self::new(ClientProtocol::Https, None)
  }
}

impl Lookup {
  fn new(protocol: ClientProtocol, hub: Option<String>) -> Self {
    Self {
      client: Client::new(ClientConfig {
        protocol,
        // the platform of most clusters
        platform_resolver: Some(Box::new(linux_amd64_resolver)),
        ..Default::default()
      }),
      hub,
    }
  }

  fn reference(&self, image: &str) -> Option<Reference> {
    let mut reference: Reference = image.parse().ok()?;
    if let Some(hub) = &self.hub
      && reference.resolve_registry() == "index.docker.io"
    {
      reference.set_mirror_registry(hub.clone());
    }
    Some(reference)
  }

  /// The digest of a public image, `None` if it needs a login, is missing or the registry is
  /// unreachable.
  pub async fn public_digest(&self, image: &str) -> Option<String> {
    let reference = self.reference(image)?;
    self
      .client
      .fetch_manifest_digest(&reference, &RegistryAuth::Anonymous)
      .await
      .ok()
  }

  /// The TCP ports a public image declares with `EXPOSE`, of its linux/amd64 variant for
  /// multi-platform images.
  pub async fn exposed_ports(&self, image: &str) -> Option<Vec<u16>> {
    let reference = self.reference(image)?;
    let (_, _, config) = self
      .client
      .pull_manifest_and_config(&reference, &RegistryAuth::Anonymous)
      .await
      .ok()?;
    let config: Value = serde_json::from_str(&config).ok()?;
    Some(ports(&config["config"]["ExposedPorts"]))
  }
}

#[cfg(test)]
pub mod test {
  use serde_json::json;
  use sha2::{Digest, Sha256};
  use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path},
  };

  use super::*;

  /// Plain HTTP, Docker Hub is `hub` if given.
  pub fn lookup(hub: Option<String>) -> Lookup {
    Lookup::new(ClientProtocol::Http, hub)
  }

  pub fn digest(content: &[u8]) -> String {
    let hex: String = Sha256::digest(content)
      .iter()
      .map(|b| format!("{b:02x}"))
      .collect();
    format!("sha256:{hex}")
  }

  #[test]
  fn ports_and_repositories() {
    let exposed = json!({ "8080/tcp": {}, "53/udp": {}, "443/tcp": {}, "9000": {} });
    assert_eq!(ports(&exposed), [443, 8080, 9000]);
    assert!(ports(&Value::Null).is_empty());
    assert!(same_repository(
      "nginx:alpine",
      "docker.io/library/nginx@sha256:{}"
        .replace("{}", &"a".repeat(64))
        .as_str()
    ));
    assert!(same_repository(
      "traefik/whoami",
      "index.docker.io/traefik/whoami"
    ));
    assert!(!same_repository("nginx", "ghcr.io/library/nginx"));
    assert!(!same_repository("nginx", "Not A Ref"));
  }

  #[tokio::test]
  async fn public_images_need_an_anonymous_token() {
    let server = MockServer::start().await;
    let found = digest(b"app");
    let challenge = format!(
      r#"Bearer realm="{}/token",service="reg",scope="repository:org/app:pull""#,
      server.uri()
    );
    Mock::given(method("GET"))
      .and(path("/token"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "token": "anon" })))
      .mount(&server)
      .await;
    Mock::given(method("HEAD"))
      .and(path("/v2/org/app/manifests/v1"))
      .and(header("authorization", "Bearer anon"))
      .respond_with(
        ResponseTemplate::new(200).insert_header("docker-content-digest", found.as_str()),
      )
      .mount(&server)
      .await;
    Mock::given(method("GET"))
      .and(path("/v2/"))
      .respond_with(
        ResponseTemplate::new(401).insert_header("www-authenticate", challenge.as_str()),
      )
      .mount(&server)
      .await;
    Mock::given(method("HEAD"))
      .respond_with(
        ResponseTemplate::new(401).insert_header("www-authenticate", challenge.as_str()),
      )
      .mount(&server)
      .await;
    let image = format!("{}/org/app:v1", server.address());
    assert_eq!(lookup(None).public_digest(&image).await, Some(found));
    let missing = format!("{}/org/app:v2", server.address());
    assert_eq!(lookup(None).public_digest(&missing).await, None);
  }

  #[tokio::test]
  async fn exposed_ports_of_a_multi_platform_image() {
    let server = MockServer::start().await;
    let config = json!({ "config": { "ExposedPorts": { "80/tcp": {} } } }).to_string();
    let image_manifest = json!({
      "schemaVersion": 2,
      "mediaType": "application/vnd.oci.image.manifest.v1+json",
      "config": {
        "mediaType": "application/vnd.oci.image.config.v1+json",
        "digest": digest(config.as_bytes()),
        "size": config.len(),
      },
      "layers": [],
    })
    .to_string();
    let index = json!({
      "schemaVersion": 2,
      "mediaType": "application/vnd.oci.image.index.v1+json",
      "manifests": [
        { "mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": digest(b"arm"), "size": 3,
          "platform": { "os": "linux", "architecture": "arm64" } },
        { "mediaType": "application/vnd.oci.image.manifest.v1+json", "digest": digest(image_manifest.as_bytes()),
          "size": image_manifest.len(), "platform": { "os": "linux", "architecture": "amd64" } },
      ],
    })
    .to_string();
    let serve = |media: &str, body: &str| {
      ResponseTemplate::new(200)
        .insert_header("content-type", media)
        .insert_header("docker-content-digest", digest(body.as_bytes()).as_str())
        .set_body_string(body)
    };
    Mock::given(path("/v2/org/app/manifests/v1"))
      .respond_with(serve("application/vnd.oci.image.index.v1+json", &index))
      .mount(&server)
      .await;
    Mock::given(path(format!(
      "/v2/org/app/manifests/{}",
      digest(image_manifest.as_bytes())
    )))
    .respond_with(serve(
      "application/vnd.oci.image.manifest.v1+json",
      &image_manifest,
    ))
    .mount(&server)
    .await;
    Mock::given(path(format!(
      "/v2/org/app/blobs/{}",
      digest(config.as_bytes())
    )))
    .respond_with(ResponseTemplate::new(200).set_body_string(config.clone()))
    .mount(&server)
    .await;
    let image = format!("{}/org/app:v1", server.address());
    assert_eq!(lookup(None).exposed_ports(&image).await, Some(vec![80]));
    let gone = format!("{}/org/gone", server.address());
    assert_eq!(lookup(None).exposed_ports(&gone).await, None);
  }

  #[tokio::test]
  async fn private_and_missing_images_are_not_public() {
    let server = MockServer::start().await;
    let open = digest(b"open");
    Mock::given(method("HEAD"))
      .and(path("/v2/library/open/manifests/latest"))
      .respond_with(
        ResponseTemplate::new(200).insert_header("docker-content-digest", open.as_str()),
      )
      .mount(&server)
      .await;
    Mock::given(method("HEAD"))
      .and(path("/v2/library/private/manifests/latest"))
      .respond_with(ResponseTemplate::new(401))
      .mount(&server)
      .await;
    // Docker Hub names go to the hub of the test
    let hub = lookup(Some(server.address().to_string()));
    assert_eq!(hub.public_digest("open").await, Some(open));
    assert_eq!(hub.public_digest("private").await, None);
    assert_eq!(hub.public_digest("gone").await, None);
    assert_eq!(lookup(None).public_digest("127.0.0.1:1/app").await, None);
  }
}
