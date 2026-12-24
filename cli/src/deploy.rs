//! `kuiper deploy`: retag and push a local image, then create the app or redeploy it.
use std::{collections::BTreeMap, time::Duration};

use centaurus::{bail, error::Result, eyre::ContextCompat};
use clap::Args;

use crate::{
  api::{Api, NewApp},
  docker::{Docker, tag_of},
  ui::Ui,
  wait::wait_ready,
};

#[derive(Args, Debug, Default)]
pub struct DeployArgs {
  /// Name of the app, also the name of its image on the registry. Asked for if missing.
  pub app: Option<String>,
  /// The local image to push, e.g. `myapp:v2`. Asked for if missing.
  pub image: Option<String>,
  /// Tag to push and deploy, the tag of the local image by default.
  #[arg(long)]
  pub tag: Option<String>,
  /// Port the app listens on. Only used when the app is created.
  #[arg(long)]
  pub port: Option<u16>,
  /// Hostname to expose the port on. Only used when the app is created.
  #[arg(long)]
  pub host: Option<String>,
  /// Environment variable `KEY=VALUE`, repeatable. Only used when the app is created.
  #[arg(long = "env", value_parser = parse_pair)]
  pub env: Vec<(String, String)>,
  /// Secret environment variable `KEY=VALUE`, repeatable. Only used when the app is created.
  #[arg(long = "secret", value_parser = parse_pair)]
  pub secrets: Vec<(String, String)>,
  /// Number of replicas. Only used when the app is created.
  #[arg(long)]
  pub replicas: Option<u32>,
  /// Return right after the deploy was requested.
  #[arg(long)]
  pub no_wait: bool,
  /// Seconds to wait for the app to become ready.
  #[arg(long, default_value_t = 300)]
  pub timeout: u64,
}

impl DeployArgs {
  fn has_spec(&self) -> bool {
    self.port.is_some()
      || self.host.is_some()
      || !self.env.is_empty()
      || !self.secrets.is_empty()
      || self.replicas.is_some()
  }
}

pub fn parse_pair(s: &str) -> std::result::Result<(String, String), String> {
  match s.split_once('=') {
    Some((k, v)) if !k.is_empty() => Ok((k.into(), v.into())),
    _ => Err(format!("expected KEY=VALUE, got {s:?}")),
  }
}

const NAME_RULE: &str = "The app name must be a lowercase DNS label";

/// A lowercase DNS label, like the server checks.
fn valid_name(name: &str) -> bool {
  !name.is_empty()
    && name.len() <= 63
    && name
      .chars()
      .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    && !name.starts_with('-')
    && !name.ends_with('-')
}

/// Asks for the settings missing from the flags.
fn ask_missing(app: &mut NewApp, args: &DeployArgs) -> Result<()> {
  if app.port.is_none() {
    let port: String = cliclack::input("Port the app listens on")
      .placeholder("none")
      .required(false)
      .validate(|s: &String| {
        if s.is_empty() || s.parse::<u16>().is_ok_and(|p| p > 0) {
          Ok(())
        } else {
          Err("Enter a port from 1 to 65535")
        }
      })
      .interact()?;
    app.port = port.parse().ok();
  }
  if app.port.is_some() && app.host.is_none() {
    let host: String = cliclack::input("Hostname to expose it on")
      .placeholder("none")
      .required(false)
      .interact()?;
    app.host = Some(host).filter(|h| !h.is_empty());
  }
  if args.env.is_empty() {
    loop {
      let pair: String = cliclack::input("Environment variable KEY=VALUE")
        .placeholder("empty to continue")
        .required(false)
        .validate(|s: &String| {
          if s.is_empty() {
            Ok(())
          } else {
            parse_pair(s).map(|_| ())
          }
        })
        .interact()?;
      let Ok((k, v)) = parse_pair(&pair) else {
        break;
      };
      app.env.insert(k, v);
    }
  }
  Ok(())
}

pub async fn deploy(
  api: &Api,
  docker: &Docker,
  token: &str,
  ui: Ui,
  args: DeployArgs,
  interval: Duration,
) -> Result<()> {
  let app = match args.app.clone() {
    Some(app) => app,
    None if ui.tty => cliclack::input("Name of the app")
      .placeholder("my-app")
      .validate(|s: &String| {
        if valid_name(s) {
          Ok(())
        } else {
          Err(NAME_RULE)
        }
      })
      .interact()?,
    None => {
      bail!("No app name given");
    }
  };
  if !valid_name(&app) {
    bail!(NAME_RULE);
  }
  let image = match args.image.clone() {
    Some(image) => image,
    None if ui.tty => cliclack::input("Local image to push")
      .placeholder("my-app:latest")
      .interact()?,
    None => {
      bail!("No image given");
    }
  };
  let registry = api
    .registry_host()
    .await?
    .context("The registry of this Kuiper instance is disabled")?;
  let tag = args
    .tag
    .clone()
    .unwrap_or_else(|| tag_of(&image).to_string());
  let target = format!("{registry}/{}:{tag}", app);
  let existing = api.app(&app).await?;

  let new_app = if existing.is_none() {
    let mut app = NewApp {
      name: app.clone(),
      image: target.clone(),
      port: args.port,
      host: args.host.clone(),
      replicas: args.replicas,
      env: args.env.iter().cloned().collect::<BTreeMap<_, _>>(),
      secrets: args.secrets.iter().cloned().collect(),
    };
    if ui.tty {
      ask_missing(&mut app, &args)?;
    }
    Some(app)
  } else {
    if args.has_spec() {
      ui.warn("The app exists, its settings stay as they are, change them in the UI.");
    }
    None
  };

  ui.task(
    format!("Pushing {} as {target}", image),
    format!("Pushed {target}"),
    docker.push(&registry, token, &image, &target),
  )
  .await?;

  let before = match (&existing, &new_app) {
    (Some(details), _) => {
      ui.task(
        format!("Redeploying {}", app),
        format!("Redeploy of {} requested", app),
        api.redeploy(&app, &tag),
      )
      .await?;
      Some(details.status.redeploy_at.clone())
    }
    (None, Some(new)) => {
      ui.task(
        format!("Creating {}", app),
        format!("Created {}", app),
        api.create_app(new),
      )
      .await?;
      None
    }
    (None, None) => unreachable!(),
  };

  let page = api.url.join(&format!("apps/{}", app))?;
  if args.no_wait {
    ui.info(format!("Follow the rollout at {page}"));
    return Ok(());
  }
  let step = ui.step("Waiting for rollout");
  let timeout = Duration::from_secs(args.timeout);
  match wait_ready(api, &app, before, &step, interval, timeout).await {
    Ok(details) => {
      // a spinner ends on one line, the URLs get their own entry
      step.done(format!("{app} is ready"));
      let mut links: Vec<String> = details
        .status
        .urls
        .iter()
        .map(|u| format!("Open {u}"))
        .collect();
      links.push(format!("Details at {page}"));
      ui.info(links.join("\n"));
      Ok(())
    }
    Err(e) => {
      step.fail(&e);
      ui.info(format!("Details at {page}"));
      Err(e)
    }
  }
}

#[cfg(test)]
mod test {
  use serde_json::{Value, json};
  use url::Url;
  use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, method, path},
  };

  use super::*;
  use crate::docker::test::{fake, log};

  const READY: &str = r#"{ "type": "Ready", "status": "True", "reason": "Ready", "message": "" }"#;

  fn status(redeploy_at: Option<&str>) -> Value {
    json!({ "status": {
      "redeployAt": redeploy_at,
      "conditions": [serde_json::from_str::<Value>(READY).unwrap()],
      "urls": ["https://web.example.com"],
    } })
  }

  async fn registry(server: &MockServer, host: Option<&str>) {
    Mock::given(path("/api/registry/info"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "host": host })))
      .mount(server)
      .await;
  }

  fn args(app: &str, image: &str) -> DeployArgs {
    DeployArgs {
      app: Some(app.into()),
      image: Some(image.into()),
      timeout: 5,
      ..Default::default()
    }
  }

  async fn run(server: &MockServer, docker: &Docker, args: DeployArgs) -> Result<()> {
    let api = Api::new(Url::parse(&server.uri()).unwrap(), "kpr_t".into());
    deploy(
      &api,
      docker,
      "kpr_t",
      Ui { tty: false },
      args,
      Duration::ZERO,
    )
    .await
  }

  #[test]
  fn pairs_and_names() {
    assert_eq!(parse_pair("A=1").unwrap(), ("A".into(), "1".into()));
    assert_eq!(parse_pair("A=b=c").unwrap(), ("A".into(), "b=c".into()));
    assert_eq!(parse_pair("A=").unwrap(), ("A".into(), String::new()));
    assert!(parse_pair("A").is_err());
    assert!(parse_pair("=1").is_err());
    for name in ["web", "a-1", "x"] {
      assert!(valid_name(name), "{name}");
    }
    for name in ["", "Web", "-a", "a-", "a_b", &"a".repeat(64)] {
      assert!(!valid_name(name), "{name}");
    }
  }

  #[tokio::test]
  async fn creates_a_missing_app() {
    let server = MockServer::start().await;
    registry(&server, Some("r.io")).await;
    // missing before the create, ready after it
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(404))
      .up_to_n_times(1)
      .mount(&server)
      .await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(200).set_body_json(status(None)))
      .mount(&server)
      .await;
    Mock::given(method("POST"))
      .and(path("/api/apps"))
      .and(body_json(json!({
        "name": "web",
        "spec": {
          "image": "r.io/web:v2",
          "env": { "A": "1" },
          "ports": [{ "name": "http", "port": 80 }],
          "hosts": [{ "host": "web.example.com" }],
        },
        "secrets": { "S": "x" },
      })))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "name": "web" })))
      .expect(1)
      .mount(&server)
      .await;

    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    let mut args = args("web", "local:v2");
    args.port = Some(80);
    args.host = Some("web.example.com".into());
    args.env = vec![("A".into(), "1".into())];
    args.secrets = vec![("S".into(), "x".into())];
    run(&server, &docker, args).await.unwrap();
    assert!(log(dir.path()).contains(&"--config CFG push r.io/web:v2".to_string()));
  }

  #[tokio::test]
  async fn redeploys_an_existing_app() {
    let server = MockServer::start().await;
    registry(&server, Some("r.io")).await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(200).set_body_json(status(Some("r1"))))
      .up_to_n_times(2)
      .mount(&server)
      .await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(200).set_body_json(status(Some("r2"))))
      .mount(&server)
      .await;
    Mock::given(method("POST"))
      .and(path("/api/webhook/web"))
      .and(body_json(json!({ "tag": "latest" })))
      .respond_with(ResponseTemplate::new(202))
      .expect(1)
      .mount(&server)
      .await;
    Mock::given(path("/api/apps"))
      .respond_with(ResponseTemplate::new(200))
      .expect(0)
      .mount(&server)
      .await;

    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    let mut args = args("web", "local");
    args.port = Some(80);
    run(&server, &docker, args).await.unwrap();
    // a ready app with the old request is not taken as done
    let gets = server
      .received_requests()
      .await
      .unwrap()
      .iter()
      .filter(|r| r.url.path() == "/api/apps/web")
      .count();
    assert_eq!(gets, 3);
    assert!(log(dir.path()).contains(&"tag local r.io/web:latest".to_string()));
  }

  #[tokio::test]
  async fn no_wait_and_explicit_tag() {
    let server = MockServer::start().await;
    registry(&server, Some("r.io")).await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(200).set_body_json(status(Some("r1"))))
      .expect(1)
      .mount(&server)
      .await;
    Mock::given(method("POST"))
      .and(path("/api/webhook/web"))
      .and(body_json(json!({ "tag": "abc" })))
      .respond_with(ResponseTemplate::new(202))
      .expect(1)
      .mount(&server)
      .await;

    let dir = tempfile::tempdir().unwrap();
    let mut args = args("web", "local:v1");
    args.tag = Some("abc".into());
    args.no_wait = true;
    run(&server, &fake(dir.path(), "none"), args).await.unwrap();
  }

  #[tokio::test]
  async fn stops_before_the_api_when_the_push_fails() {
    let server = MockServer::start().await;
    registry(&server, Some("r.io")).await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(404))
      .mount(&server)
      .await;
    Mock::given(method("POST"))
      .respond_with(ResponseTemplate::new(200))
      .expect(0)
      .mount(&server)
      .await;
    let dir = tempfile::tempdir().unwrap();
    let err = run(&server, &fake(dir.path(), "push"), args("web", "local"))
      .await
      .unwrap_err();
    assert!(err.to_string().contains("docker push failed"), "{err}");
  }

  #[tokio::test]
  async fn refuses_bad_names_and_a_disabled_registry() {
    let server = MockServer::start().await;
    registry(&server, None).await;
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    let err = run(&server, &docker, args("Web", "local"))
      .await
      .unwrap_err();
    assert!(err.to_string().contains("DNS label"), "{err}");
    let err = run(&server, &docker, args("web", "local"))
      .await
      .unwrap_err();
    assert!(err.to_string().contains("registry"), "{err}");
    assert!(log(dir.path()).is_empty());
  }

  #[tokio::test]
  async fn missing_names_fail_without_a_terminal() {
    let server = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    let mut no_app = args("web", "local");
    no_app.app = None;
    let err = run(&server, &docker, no_app).await.unwrap_err();
    assert!(err.to_string().contains("No app name"), "{err}");
    let mut no_image = args("web", "local");
    no_image.image = None;
    let err = run(&server, &docker, no_image).await.unwrap_err();
    assert!(err.to_string().contains("No image"), "{err}");
    assert!(server.received_requests().await.unwrap().is_empty());
  }
}
