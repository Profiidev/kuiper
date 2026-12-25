//! The Kuiper HTTP API, authenticated with an access token.
use std::collections::BTreeMap;

use centaurus::{bail, error::Result};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use url::Url;

#[derive(Clone)]
pub struct Api {
  client: Client,
  pub url: Url,
  token: String,
}

#[derive(Deserialize, Debug, PartialEq)]
pub struct AppInfo {
  pub name: String,
  pub image: String,
  pub ready: bool,
  pub reason: String,
  #[serde(default)]
  pub urls: Vec<String>,
}

#[derive(Deserialize, Debug, Default, Clone)]
pub struct AppDetails {
  #[serde(default)]
  pub spec: Value,
  #[serde(default)]
  pub status: AppStatus,
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
  #[serde(default)]
  pub conditions: Vec<Condition>,
  #[serde(default)]
  pub redeploy_at: Option<String>,
  /// Image the operator resolved last.
  #[serde(default)]
  pub image: Option<String>,
  #[serde(default)]
  pub urls: Vec<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Condition {
  #[serde(rename = "type")]
  pub type_: String,
  pub status: String,
  #[serde(default)]
  pub reason: String,
  #[serde(default)]
  pub message: String,
}

/// A provider an app can pick by name.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct ProviderInfo {
  pub kind: String,
  pub name: String,
  pub default: bool,
  /// Apps may choose whether traffic is proxied, DNS providers only.
  #[serde(default)]
  pub proxy: bool,
  /// The proxy setting of hosts that choose none.
  #[serde(default)]
  pub proxied: Option<bool>,
  pub ready: bool,
}

/// The provider of a field that names one.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub enum Choice {
  /// The default provider, the field is left out.
  #[default]
  Default,
  /// No provider at all, the field is null.
  Off,
  Named(String),
}

impl Choice {
  fn json(&self) -> Option<Value> {
    match self {
      Choice::Default => None,
      Choice::Off => Some(Value::Null),
      Choice::Named(name) => Some(json!(name)),
    }
  }

  /// The `provider` of a claim, which has no "none".
  fn provider(&self) -> Value {
    match self {
      Choice::Named(name) => json!({ "provider": name }),
      _ => json!({}),
    }
  }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Oidc {
  pub provider: Choice,
  pub groups: Vec<String>,
  pub users: Vec<String>,
  pub redirect_path: Option<String>,
  pub forward_auth: bool,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Network {
  pub provider: Choice,
  pub egress_ports: Vec<u16>,
}

/// The settings of a new app, the rest is left to the server defaults.
#[derive(Debug, Default, PartialEq)]
pub struct NewApp {
  pub name: String,
  pub image: String,
  pub port: Option<u16>,
  pub host: Option<String>,
  pub replicas: Option<u32>,
  pub env: BTreeMap<String, String>,
  pub secrets: BTreeMap<String, String>,
  pub ingress: Choice,
  pub cert: Choice,
  pub dns: Choice,
  pub proxied: Option<bool>,
  /// `None` leaves the integration out.
  pub database: Option<Choice>,
  pub storage: Option<Choice>,
  pub oidc: Option<Oidc>,
  pub network: Option<Network>,
}

impl NewApp {
  pub fn body(&self) -> Value {
    let mut spec = json!({ "image": self.image, "env": self.env });
    if let Some(port) = self.port {
      spec["ports"] = json!([{ "name": "http", "port": port }]);
      // the providers of the ingress only matter for a host
      if let Some(host) = &self.host {
        let mut entry = json!({ "host": host });
        if let Some(cert) = self.cert.json() {
          entry["cert"] = cert;
        }
        if let Some(dns) = self.dns.json() {
          entry["dns"] = dns;
        }
        if let Some(proxied) = self.proxied {
          entry["proxied"] = json!(proxied);
        }
        spec["hosts"] = json!([entry]);
        if let Some(ingress) = self.ingress.json() {
          spec["ingress"] = ingress;
        }
      }
    }
    if let Some(replicas) = self.replicas {
      spec["replicas"] = json!(replicas);
    }
    if let Some(database) = &self.database {
      spec["database"] = database.provider();
    }
    if let Some(storage) = &self.storage {
      spec["storage"] = storage.provider();
    }
    if let Some(oidc) = &self.oidc {
      let mut claim = oidc.provider.provider();
      claim["groups"] = json!(oidc.groups);
      claim["users"] = json!(oidc.users);
      claim["forwardAuth"] = json!(oidc.forward_auth);
      if let Some(path) = &oidc.redirect_path {
        claim["redirectPath"] = json!(path);
      }
      spec["oidc"] = claim;
    }
    if let Some(network) = &self.network {
      let mut claim = network.provider.provider();
      claim["egressPorts"] = json!(network.egress_ports);
      spec["network"] = claim;
    }
    json!({ "name": self.name, "spec": spec, "secrets": self.secrets })
  }
}

#[derive(Deserialize)]
struct RegistryInfo {
  host: Option<String>,
}

pub fn client() -> Client {
  Client::builder()
    .user_agent(concat!("kuiper-cli/", env!("CARGO_PKG_VERSION")))
    .build()
    .expect("Failed to build the HTTP client")
}

fn endpoint(url: &Url, path: &str) -> Result<Url> {
  Ok(url.join(&format!("api/{path}"))?)
}

/// The response if it succeeded, else an error with the message of the server.
async fn check(res: Response) -> Result<Response> {
  let status = res.status();
  if status.is_success() {
    return Ok(res);
  }
  let text = res.text().await.unwrap_or_default();
  if status == StatusCode::UNAUTHORIZED {
    bail!("The token is invalid or expired, log in again with \"kuiper login\"");
  }
  if text.is_empty() {
    bail!("The server answered {status}");
  }
  bail!("The server answered {status}: {text}");
}

impl Api {
  pub fn new(url: Url, token: String) -> Self {
    Self {
      client: client(),
      url,
      token,
    }
  }

  /// Exchanges a login code of the frontend for an access token.
  pub async fn request_token(url: &Url, code: &str) -> Result<String> {
    let mut url = endpoint(url, "cli")?;
    url.query_pairs_mut().append_pair("code", code);
    let res = check(client().put(url).send().await?).await?;
    Ok(res.text().await?)
  }

  pub fn token(&self) -> &str {
    &self.token
  }

  fn req(&self, method: Method, path: &str) -> Result<RequestBuilder> {
    Ok(
      self
        .client
        .request(method, endpoint(&self.url, path)?)
        .bearer_auth(&self.token),
    )
  }

  async fn json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
    let res = check(self.req(Method::GET, path)?.send().await?).await?;
    Ok(res.json().await?)
  }

  /// Host of the built-in registry, `None` if it is disabled. Also checks the token.
  pub async fn registry_host(&self) -> Result<Option<String>> {
    Ok(self.json::<RegistryInfo>("registry/info").await?.host)
  }

  pub async fn apps(&self) -> Result<Vec<AppInfo>> {
    self.json("apps").await
  }

  /// The providers apps may use, `None` if the user may not list them.
  pub async fn providers(&self) -> Result<Option<Vec<ProviderInfo>>> {
    let res = self.req(Method::GET, "apps/providers")?.send().await?;
    if res.status() == StatusCode::FORBIDDEN {
      return Ok(None);
    }
    Ok(Some(check(res).await?.json().await?))
  }

  /// `None` if the app does not exist or the token may not see it.
  pub async fn app(&self, name: &str) -> Result<Option<AppDetails>> {
    let res = self
      .req(Method::GET, &format!("apps/{name}"))?
      .send()
      .await?;
    if res.status() == StatusCode::NOT_FOUND {
      return Ok(None);
    }
    Ok(Some(check(res).await?.json().await?))
  }

  pub async fn create_app(&self, app: &NewApp) -> Result<()> {
    let req = self.req(Method::POST, "apps")?.json(&app.body());
    check(req.send().await?).await?;
    Ok(())
  }

  /// Deploys `tag` of the app's registry image again.
  /// Asks for a redeploy, `tag` first points the app at that tag of its registry image.
  pub async fn redeploy(&self, name: &str, tag: Option<&str>) -> Result<()> {
    let body = match tag {
      Some(tag) => json!({ "tag": tag }),
      None => json!({}),
    };
    let req = self
      .req(Method::POST, &format!("webhook/{name}"))?
      .json(&body);
    check(req.send().await?).await?;
    Ok(())
  }

  /// Points the app at `image`, the rest of its spec stays.
  pub async fn set_image(&self, name: &str, image: &str) -> Result<()> {
    let mut app: Value = self.json(&format!("apps/{name}")).await?;
    let mut spec = app["spec"].take();
    spec["image"] = json!(image);
    let req = self
      .req(Method::PUT, &format!("apps/{name}"))?
      .json(&json!({ "spec": spec }));
    check(req.send().await?).await?;
    Ok(())
  }
}

#[cfg(test)]
mod test {
  use serde_json::json;
  use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, header, method, path, query_param},
  };

  use super::*;

  async fn api(server: &MockServer) -> Api {
    Api::new(Url::parse(&server.uri()).unwrap(), "kpr_t".into())
  }

  #[test]
  fn endpoints_keep_a_sub_path() {
    let url = Url::parse("https://a.b/kuiper/").unwrap();
    assert_eq!(
      endpoint(&url, "apps").unwrap().as_str(),
      "https://a.b/kuiper/api/apps"
    );
    let url = Url::parse("https://a.b").unwrap();
    assert_eq!(
      endpoint(&url, "cli").unwrap().as_str(),
      "https://a.b/api/cli"
    );
  }

  #[test]
  fn new_app_body() {
    let mut app = NewApp {
      name: "web".into(),
      image: "r.io/web:v1".into(),
      ..Default::default()
    };
    // a host without a port has nowhere to go
    app.host = Some("web.example.com".into());
    assert_eq!(
      app.body(),
      json!({ "name": "web", "spec": { "image": "r.io/web:v1", "env": {} }, "secrets": {} })
    );
    app.port = Some(8080);
    app.replicas = Some(2);
    app.env.insert("A".into(), "1".into());
    app.secrets.insert("S".into(), "x".into());
    assert_eq!(
      app.body(),
      json!({
        "name": "web",
        "spec": {
          "image": "r.io/web:v1",
          "env": { "A": "1" },
          "ports": [{ "name": "http", "port": 8080 }],
          "hosts": [{ "host": "web.example.com" }],
          "replicas": 2,
        },
        "secrets": { "S": "x" },
      })
    );
  }

  #[test]
  fn new_app_body_with_providers() {
    let app = NewApp {
      name: "web".into(),
      image: "i".into(),
      port: Some(80),
      host: Some("web.example.com".into()),
      ingress: Choice::Named("traefik".into()),
      cert: Choice::Off,
      dns: Choice::Default,
      proxied: Some(true),
      database: Some(Choice::Default),
      storage: Some(Choice::Named("minio".into())),
      oidc: Some(Oidc {
        provider: Choice::Named("positron".into()),
        groups: vec!["Web".into()],
        users: vec![],
        redirect_path: Some("/cb".into()),
        forward_auth: true,
      }),
      network: Some(Network {
        provider: Choice::Default,
        egress_ports: vec![5432],
      }),
      ..Default::default()
    };
    assert_eq!(
      app.body()["spec"],
      json!({
        "image": "i",
        "env": {},
        "ports": [{ "name": "http", "port": 80 }],
        "hosts": [{ "host": "web.example.com", "cert": null, "proxied": true }],
        "ingress": "traefik",
        "database": {},
        "storage": { "provider": "minio" },
        "oidc": {
          "provider": "positron", "groups": ["Web"], "users": [],
          "redirectPath": "/cb", "forwardAuth": true,
        },
        "network": { "egressPorts": [5432] },
      })
    );
  }

  #[tokio::test]
  async fn providers_are_none_when_forbidden() {
    let server = MockServer::start().await;
    Mock::given(path("/api/apps/providers"))
      .respond_with(ResponseTemplate::new(403))
      .mount(&server)
      .await;
    assert_eq!(api(&server).await.providers().await.unwrap(), None);
    server.reset().await;
    Mock::given(path("/api/apps/providers"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
        "kind": "DnsProvider", "name": "cf", "variant": "cloudflare", "default": true,
        "proxy": true, "proxied": false, "ready": true, "reason": "Ready", "message": "",
      }])))
      .mount(&server)
      .await;
    let list = api(&server).await.providers().await.unwrap().unwrap();
    assert_eq!(list[0].name, "cf");
    assert!(list[0].proxy);
  }

  #[tokio::test]
  async fn requests_send_the_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
      .and(path("/api/registry/info"))
      .and(header("authorization", "Bearer kpr_t"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "host": "r.io" })))
      .expect(1)
      .mount(&server)
      .await;
    assert_eq!(
      api(&server).await.registry_host().await.unwrap().as_deref(),
      Some("r.io")
    );
  }

  #[tokio::test]
  async fn errors_carry_the_server_message() {
    let server = MockServer::start().await;
    Mock::given(path("/api/apps"))
      .respond_with(ResponseTemplate::new(409).set_body_string("taken"))
      .mount(&server)
      .await;
    Mock::given(path("/api/registry/info"))
      .respond_with(ResponseTemplate::new(401))
      .mount(&server)
      .await;
    let api = api(&server).await;
    let err = api.create_app(&NewApp::default()).await.unwrap_err();
    assert!(err.to_string().contains("409 Conflict: taken"), "{err}");
    let err = api.registry_host().await.unwrap_err();
    assert!(err.to_string().contains("kuiper login"), "{err}");
  }

  #[tokio::test]
  async fn missing_app_is_none() {
    let server = MockServer::start().await;
    Mock::given(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(404))
      .mount(&server)
      .await;
    Mock::given(path("/api/apps/api"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({
        "name": "api",
        "status": { "redeployAt": "r1", "conditions": [
          { "type": "Ready", "status": "True", "reason": "Ready", "message": "" }
        ] }
      })))
      .mount(&server)
      .await;
    let api = api(&server).await;
    assert!(api.app("web").await.unwrap().is_none());
    let app = api.app("api").await.unwrap().unwrap();
    assert_eq!(app.status.redeploy_at.as_deref(), Some("r1"));
    assert_eq!(app.status.conditions[0].type_, "Ready");
  }

  #[tokio::test]
  async fn redeploy_and_token_exchange() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
      .and(path("/api/webhook/web"))
      .and(body_json(json!({ "tag": "v2" })))
      .respond_with(ResponseTemplate::new(202))
      .expect(1)
      .mount(&server)
      .await;
    Mock::given(method("PUT"))
      .and(path("/api/cli"))
      .and(query_param("code", "c1"))
      .respond_with(ResponseTemplate::new(200).set_body_string("kpr_new"))
      .expect(1)
      .mount(&server)
      .await;
    api(&server)
      .await
      .redeploy("web", Some("v2"))
      .await
      .unwrap();
    let url = Url::parse(&server.uri()).unwrap();
    assert_eq!(Api::request_token(&url, "c1").await.unwrap(), "kpr_new");
  }
}
