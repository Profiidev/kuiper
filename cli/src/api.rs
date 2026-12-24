//! The Kuiper HTTP API, authenticated with an access token.
use std::collections::BTreeMap;

use centaurus::{bail, error::Result};
use reqwest::{Client, Method, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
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
  pub status: AppStatus,
}

#[derive(Deserialize, Debug, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
  #[serde(default)]
  pub conditions: Vec<Condition>,
  #[serde(default)]
  pub redeploy_at: Option<String>,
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
}

impl NewApp {
  pub fn body(&self) -> Value {
    let mut spec = json!({ "image": self.image, "env": self.env });
    if let Some(port) = self.port {
      spec["ports"] = json!([{ "name": "http", "port": port }]);
      if let Some(host) = &self.host {
        spec["hosts"] = json!([{ "host": host }]);
      }
    }
    if let Some(replicas) = self.replicas {
      spec["replicas"] = json!(replicas);
    }
    json!({ "name": self.name, "spec": spec, "secrets": self.secrets })
  }
}

#[derive(Deserialize)]
struct RegistryInfo {
  host: Option<String>,
}

fn client() -> Client {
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
  pub async fn redeploy(&self, name: &str, tag: &str) -> Result<()> {
    #[derive(Serialize)]
    struct Body<'a> {
      tag: &'a str,
    }
    let req = self
      .req(Method::POST, &format!("webhook/{name}"))?
      .json(&Body { tag });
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
    api(&server).await.redeploy("web", "v2").await.unwrap();
    let url = Url::parse(&server.uri()).unwrap();
    assert_eq!(Api::request_token(&url, "c1").await.unwrap(), "kpr_new");
  }
}
