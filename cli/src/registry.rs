//! Asks the registry of an image reference whether anyone may pull it, like the cluster would.
use reqwest::{Client, Method, Response, StatusCode, header};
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

/// The parts of an image reference, with the defaults of docker filled in.
#[derive(Debug, PartialEq)]
pub struct ImageRef {
  /// Host of the registry, `docker.io` for Docker Hub.
  pub host: String,
  pub path: String,
  pub tag: String,
  pub digest: Option<String>,
}

impl ImageRef {
  pub fn parse(image: &str) -> Self {
    let (name, digest) = match image.split_once('@') {
      Some((name, digest)) => (name, Some(digest.to_string())),
      None => (image, None),
    };
    // a colon after the last slash starts the tag, one before it is a registry port
    let (name, tag) = match name.rsplit_once(':') {
      Some((n, t)) if !t.contains('/') => (n, t),
      _ => (name, ""),
    };
    let (host, path) = match name.split_once('/') {
      Some((h, p)) if h.contains(['.', ':']) || h == "localhost" => (h.to_string(), p.to_string()),
      _ => ("docker.io".to_string(), name.to_string()),
    };
    let path = if host == "docker.io" && !path.contains('/') {
      format!("library/{path}")
    } else {
      path
    };
    Self {
      host,
      path,
      tag: if tag.is_empty() {
        "latest".into()
      } else {
        tag.into()
      },
      digest,
    }
  }
}

const MANIFESTS: &str = "application/vnd.oci.image.index.v1+json, \
  application/vnd.docker.distribution.manifest.list.v2+json, \
  application/vnd.oci.image.manifest.v1+json, \
  application/vnd.docker.distribution.manifest.v2+json";

pub struct Lookup {
  pub client: Client,
  /// `https`, tests use plain http.
  pub scheme: &'static str,
  /// Host of Docker Hub's registry API.
  pub hub: String,
}

impl Default for Lookup {
  fn default() -> Self {
    Self {
      client: crate::api::client(),
      scheme: "https",
      hub: "registry-1.docker.io".into(),
    }
  }
}

impl Lookup {
  /// Sends `method` to `/v2/<path>/<rest>` of the image's registry, with an anonymous token if
  /// it asks for one. `token` keeps the token for the next requests.
  async fn send(
    &self,
    image: &ImageRef,
    method: Method,
    rest: &str,
    token: &mut Option<String>,
  ) -> Option<Response> {
    let host = if image.host == "docker.io" {
      &self.hub
    } else {
      &image.host
    };
    let url = format!("{}://{host}/v2/{}/{rest}", self.scheme, image.path);
    let request = |token: &Option<String>| {
      let req = self
        .client
        .request(method.clone(), &url)
        .header(header::ACCEPT, MANIFESTS);
      match token {
        Some(token) => req.bearer_auth(token),
        None => req,
      }
    };
    let mut res = request(token).send().await.ok()?;
    if res.status() == StatusCode::UNAUTHORIZED && token.is_none() {
      // public registries still want an anonymous token
      let challenge = res.headers().get(header::WWW_AUTHENTICATE)?.to_str().ok()?;
      *token = Some(self.anonymous_token(challenge).await?);
      res = request(token).send().await.ok()?;
    }
    res.status().is_success().then_some(res)
  }

  fn reference(image: &ImageRef) -> String {
    format!(
      "manifests/{}",
      image.digest.as_deref().unwrap_or(&image.tag)
    )
  }

  /// The digest of a public image, `None` if it needs a login, is missing or the registry is
  /// unreachable.
  pub async fn public_digest(&self, image: &ImageRef) -> Option<String> {
    let res = self
      .send(image, Method::HEAD, &Self::reference(image), &mut None)
      .await?;
    let digest = res.headers().get("docker-content-digest")?.to_str().ok()?;
    Some(digest.to_string())
  }

  /// The TCP ports a public image declares with `EXPOSE`, of its linux/amd64 variant for
  /// multi-platform images.
  pub async fn exposed_ports(&self, image: &ImageRef) -> Option<Vec<u16>> {
    let mut token = None;
    let get = async |rest: String, token: &mut Option<String>| -> Option<Value> {
      let res = self.send(image, Method::GET, &rest, token).await?;
      res.json::<Value>().await.ok()
    };
    let mut manifest = get(Self::reference(image), &mut token).await?;
    if let Some(list) = manifest["manifests"].as_array() {
      let platform =
        |m: &&Value| m["platform"]["os"] == "linux" && m["platform"]["architecture"] == "amd64";
      let entry = list.iter().find(platform).or(list.first())?;
      let digest = entry["digest"].as_str()?.to_string();
      manifest = get(format!("manifests/{digest}"), &mut token).await?;
    }
    let config = manifest["config"]["digest"].as_str()?.to_string();
    let config = get(format!("blobs/{config}"), &mut token).await?;
    Some(ports(&config["config"]["ExposedPorts"]))
  }

  async fn anonymous_token(&self, challenge: &str) -> Option<String> {
    let params = challenge.strip_prefix("Bearer ")?;
    let mut realm = None;
    let mut query = Vec::new();
    for part in params.split(',') {
      let (key, value) = part.trim().split_once('=')?;
      let value = value.trim_matches('"');
      match key {
        "realm" => realm = Some(value),
        _ => query.push((key, value)),
      }
    }
    // Docker Hub sends both, others either
    #[derive(serde::Deserialize)]
    struct Token {
      token: Option<String>,
      access_token: Option<String>,
    }
    let url = url::Url::parse_with_params(realm?, &query).ok()?;
    let res = self.client.get(url).send().await.ok()?;
    if !res.status().is_success() {
      return None;
    }
    let token = res.json::<Token>().await.ok()?;
    token.token.or(token.access_token)
  }
}

#[cfg(test)]
pub mod test {
  use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path, query_param},
  };

  use super::*;

  #[test]
  fn references() {
    let parse = |s| {
      let r = ImageRef::parse(s);
      (r.host, r.path, r.tag, r.digest)
    };
    let s = String::from;
    assert_eq!(
      parse("nginx"),
      (s("docker.io"), s("library/nginx"), s("latest"), None)
    );
    assert_eq!(
      parse("traefik/whoami:v1"),
      (s("docker.io"), s("traefik/whoami"), s("v1"), None)
    );
    assert_eq!(
      parse("ghcr.io/org/app:1.0@sha256:ab"),
      (s("ghcr.io"), s("org/app"), s("1.0"), Some(s("sha256:ab")))
    );
    assert_eq!(
      parse("localhost:5000/app"),
      (s("localhost:5000"), s("app"), s("latest"), None)
    );
  }

  pub fn lookup() -> Lookup {
    Lookup {
      client: Client::new(),
      scheme: "http",
      hub: "127.0.0.1:1".into(),
    }
  }

  fn image(server: &MockServer, name: &str) -> ImageRef {
    ImageRef::parse(&format!("{}/{name}", server.address()))
  }

  #[tokio::test]
  async fn public_images_need_an_anonymous_token() {
    let server = MockServer::start().await;
    let challenge = format!(
      r#"Bearer realm="{}/token",service="reg",scope="repository:org/app:pull""#,
      server.uri()
    );
    Mock::given(method("GET"))
      .and(path("/token"))
      .and(query_param("service", "reg"))
      .and(query_param("scope", "repository:org/app:pull"))
      .respond_with(
        ResponseTemplate::new(200)
          .set_body_json(serde_json::json!({ "token": "anon", "access_token": "anon" })),
      )
      .mount(&server)
      .await;
    Mock::given(method("HEAD"))
      .and(path("/v2/org/app/manifests/v1"))
      .and(header("authorization", "Bearer anon"))
      .respond_with(ResponseTemplate::new(200).insert_header("docker-content-digest", "sha256:1"))
      .mount(&server)
      .await;
    Mock::given(method("HEAD"))
      .respond_with(
        ResponseTemplate::new(401).insert_header("www-authenticate", challenge.as_str()),
      )
      .mount(&server)
      .await;
    let found = lookup().public_digest(&image(&server, "org/app:v1")).await;
    assert_eq!(found.as_deref(), Some("sha256:1"));
    // a missing tag still asks for a token, which then gets no manifest
    assert_eq!(
      lookup().public_digest(&image(&server, "org/app:v2")).await,
      None
    );
  }

  #[test]
  fn exposed_port_keys() {
    let exposed = serde_json::json!({ "8080/tcp": {}, "53/udp": {}, "443/tcp": {}, "9000": {} });
    assert_eq!(ports(&exposed), [443, 8080, 9000]);
    assert!(ports(&Value::Null).is_empty());
  }

  #[tokio::test]
  async fn exposed_ports_of_a_multi_platform_image() {
    let server = MockServer::start().await;
    let json = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);
    Mock::given(path("/v2/org/app/manifests/v1"))
      .respond_with(json(serde_json::json!({ "manifests": [
        { "digest": "sha256:arm", "platform": { "os": "linux", "architecture": "arm64" } },
        { "digest": "sha256:amd", "platform": { "os": "linux", "architecture": "amd64" } },
      ] })))
      .mount(&server)
      .await;
    Mock::given(path("/v2/org/app/manifests/sha256:amd"))
      .respond_with(json(
        serde_json::json!({ "config": { "digest": "sha256:cfg" } }),
      ))
      .mount(&server)
      .await;
    Mock::given(path("/v2/org/app/blobs/sha256:cfg"))
      .respond_with(json(
        serde_json::json!({ "config": { "ExposedPorts": { "80/tcp": {} } } }),
      ))
      .mount(&server)
      .await;
    let found = lookup().exposed_ports(&image(&server, "org/app:v1")).await;
    assert_eq!(found, Some(vec![80]));
    assert_eq!(
      lookup().exposed_ports(&image(&server, "org/gone")).await,
      None
    );
  }

  #[tokio::test]
  async fn private_and_missing_images_are_not_public() {
    let server = MockServer::start().await;
    Mock::given(method("HEAD"))
      .and(path("/v2/open/manifests/latest"))
      .respond_with(ResponseTemplate::new(200).insert_header("docker-content-digest", "sha256:2"))
      .mount(&server)
      .await;
    Mock::given(method("HEAD"))
      .and(path("/v2/private/manifests/latest"))
      .respond_with(ResponseTemplate::new(401))
      .mount(&server)
      .await;
    assert_eq!(
      lookup()
        .public_digest(&image(&server, "open"))
        .await
        .as_deref(),
      Some("sha256:2")
    );
    assert_eq!(
      lookup().public_digest(&image(&server, "private")).await,
      None
    );
    assert_eq!(lookup().public_digest(&image(&server, "gone")).await, None);
    let down = ImageRef::parse("127.0.0.1:1/app");
    assert_eq!(lookup().public_digest(&down).await, None);
  }
}
