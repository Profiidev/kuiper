use std::{path::PathBuf, time::Duration};

use centaurus::{bail, error::Result};
use clap::{Parser, Subcommand};
use url::Url;

use crate::{
  api::{Api, AppInfo},
  auth,
  config::Config,
  deploy::{DeployArgs, deploy},
  docker::Docker,
  registry::Lookup,
  ui::Ui,
};

/// Seconds between two looks at a rolling out app.
const POLL_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Parser)]
#[command(version, about, long_about = None)]
pub struct Cli {
  /// The URL of the Kuiper instance, the configured one by default.
  #[arg(long, short, global = true)]
  pub url: Option<Url>,

  /// The config file to use.
  #[arg(long, short, global = true)]
  pub config: Option<PathBuf>,

  #[command(subcommand)]
  pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
  /// Set the URL of the Kuiper instance.
  SetUrl {
    // own id, otherwise clap merges it with the global `--url`
    #[arg(id = "new_url", value_name = "URL")]
    url: Option<Url>,
  },
  /// Log in through the browser, or save the given access token.
  Login {
    /// An access token, e.g. for CI.
    token: Option<String>,
  },
  /// List the apps.
  Apps,
  /// Push a local image and create the app, or redeploy it if it exists.
  Deploy(Box<DeployArgs>),
}

impl Cli {
  pub async fn run(self, ui: Ui) -> Result<()> {
    let config = Config::load(self.config.clone()).await?;
    let url = self
      .url
      .clone()
      .or_else(|| config.as_ref().map(|c| c.app_url.clone()));
    match self.command {
      Command::SetUrl { url } => {
        let url = match url {
          Some(url) => url,
          None if ui.tty => auth::ask_url()?,
          None => {
            bail!("No URL given");
          }
        };
        let mut config = config.unwrap_or_else(|| Config::new(url.clone(), None));
        config.app_url = url;
        config.save(self.config).await?;
        ui.info("URL saved.");
      }
      Command::Login { token } => {
        let url = match url {
          Some(url) => url,
          None if ui.tty => auth::ask_url()?,
          None => {
            bail!("No URL given, pass --url or run \"kuiper set-url\" first");
          }
        };
        login(ui, url, token, config, self.config).await?;
      }
      Command::Apps => {
        let api = client(ui, url, config, self.config).await?;
        print!("{}", table(&api.apps().await?));
      }
      Command::Deploy(args) => {
        let api = client(ui, url, config, self.config).await?;
        let token = api.token().to_string();
        deploy(
          &api,
          &Docker::default(),
          &Lookup::default(),
          &token,
          ui,
          *args,
          POLL_INTERVAL,
        )
        .await?;
      }
    }
    Ok(())
  }
}

async fn login(
  ui: Ui,
  url: Url,
  token: Option<String>,
  config: Option<Config>,
  path: Option<PathBuf>,
) -> Result<Api> {
  let token = match token {
    Some(token) => token,
    None if ui.tty => auth::browser_login(ui, &url).await?,
    None => {
      bail!("No token given, pass one or run this in a terminal to log in");
    }
  };
  let api = Api::new(url.clone(), token.clone());
  // checks the token before it is saved
  api.registry_host().await?;
  let mut config = config.unwrap_or_else(|| Config::new(url.clone(), None));
  config.app_url = url;
  config.token = Some(token);
  config.save(path).await?;
  ui.info("Logged in.");
  Ok(api)
}

/// A client with the saved token, logging in first on a terminal if there is none.
async fn client(
  ui: Ui,
  url: Option<Url>,
  config: Option<Config>,
  path: Option<PathBuf>,
) -> Result<Api> {
  let Some(url) = url else {
    if ui.tty {
      let url = auth::ask_url()?;
      return login(ui, url, None, config, path).await;
    }
    bail!("Not set up, run \"kuiper login --url <url>\" first");
  };
  match config.as_ref().and_then(|c| c.token.clone()) {
    Some(token) => Ok(Api::new(url, token)),
    None if ui.tty => login(ui, url, None, config, path).await,
    None => {
      bail!("Not logged in, run \"kuiper login\" first");
    }
  }
}

fn table(apps: &[AppInfo]) -> String {
  let rows: Vec<[String; 4]> = apps
    .iter()
    .map(|a| {
      let state = if a.ready {
        "Ready".into()
      } else {
        a.reason.clone()
      };
      [a.name.clone(), state, a.image.clone(), a.urls.join(" ")]
    })
    .collect();
  let header = ["NAME", "STATE", "IMAGE", "URLS"].map(String::from);
  let mut widths = header.clone().map(|h| h.len());
  for row in &rows {
    for (w, cell) in widths.iter_mut().zip(row) {
      *w = (*w).max(cell.len());
    }
  }
  let mut out = String::new();
  for row in std::iter::once(&header).chain(&rows) {
    let line: Vec<String> = row
      .iter()
      .zip(widths)
      .map(|(cell, w)| format!("{cell:w$}"))
      .collect();
    out.push_str(line.join("  ").trim_end());
    out.push('\n');
  }
  out
}

#[cfg(test)]
mod test {
  use clap::Parser;
  use serde_json::json;
  use tempfile::TempDir;
  use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, path},
  };

  use super::*;

  #[test]
  fn apps_table() {
    let apps = vec![
      AppInfo {
        name: "web".into(),
        image: "r.io/web:v1".into(),
        ready: true,
        reason: "Ready".into(),
        urls: vec!["https://a".into(), "https://b".into()],
      },
      AppInfo {
        name: "api-server".into(),
        image: "r.io/api:v2".into(),
        ready: false,
        reason: "Progressing".into(),
        urls: vec![],
      },
    ];
    assert_eq!(
      table(&apps),
      "NAME        STATE        IMAGE        URLS\n\
       web         Ready        r.io/web:v1  https://a https://b\n\
       api-server  Progressing  r.io/api:v2\n"
    );
    assert_eq!(table(&[]), "NAME  STATE  IMAGE  URLS\n");
  }

  #[test]
  fn deploy_flags_parse() {
    let cli = Cli::parse_from([
      "kuiper",
      "deploy",
      "web",
      "img:v1",
      "--port",
      "80",
      "--env",
      "A=1",
      "--env",
      "B=2",
      "--secret",
      "S=x",
      "--no-wait",
    ]);
    let Command::Deploy(args) = cli.command else {
      panic!("not deploy");
    };
    assert_eq!(args.port, Some(80));
    assert_eq!(args.env.len(), 2);
    assert_eq!(args.secrets, [("S".to_string(), "x".to_string())]);
    assert!(args.no_wait);
    assert_eq!(args.timeout, 300);
    assert!(Cli::try_parse_from(["kuiper", "deploy", "web", "i", "--env", "bad"]).is_err());
  }

  async fn server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(path("/api/registry/info"))
      .and(header("authorization", "Bearer kpr_good"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "host": "r.io" })))
      .mount(&server)
      .await;
    Mock::given(path("/api/registry/info"))
      .respond_with(ResponseTemplate::new(401))
      .mount(&server)
      .await;
    server
  }

  #[tokio::test]
  async fn login_with_a_token_checks_and_saves_it() {
    let server = server().await;
    let dir = TempDir::new().unwrap();
    let config = dir.path().join("config.json");
    let ui = Ui { tty: false };
    let run = |token: &str| {
      Cli::parse_from([
        "kuiper",
        "--config",
        config.to_str().unwrap(),
        "--url",
        &server.uri(),
        "login",
        token,
      ])
      .run(ui)
    };
    assert!(run("kpr_bad").await.is_err());
    assert!(Config::load(Some(config.clone())).await.unwrap().is_none());
    run("kpr_good").await.unwrap();
    let saved = Config::load(Some(config.clone())).await.unwrap().unwrap();
    assert_eq!(saved.token.as_deref(), Some("kpr_good"));
    assert_eq!(saved.app_url.as_str(), format!("{}/", server.uri()));
  }

  #[tokio::test]
  async fn set_url_keeps_the_token() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("config.json");
    Config::new(Url::parse("http://old/").unwrap(), Some("kpr_t".into()))
      .save(Some(path.clone()))
      .await
      .unwrap();
    Cli::parse_from([
      "kuiper",
      "-c",
      path.to_str().unwrap(),
      "set-url",
      "http://new/",
    ])
    .run(Ui { tty: false })
    .await
    .unwrap();
    let saved = Config::load(Some(path)).await.unwrap().unwrap();
    assert_eq!(saved.app_url.as_str(), "http://new/");
    assert_eq!(saved.token.as_deref(), Some("kpr_t"));
  }

  #[tokio::test]
  async fn commands_need_a_login_without_a_terminal() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("config.json");
    let run = |args: &[&str]| {
      let mut all = vec!["kuiper", "-c", path.to_str().unwrap()];
      all.extend(args);
      Cli::parse_from(all).run(Ui { tty: false })
    };
    let err = run(&["apps"]).await.unwrap_err();
    assert!(err.to_string().contains("kuiper login --url"), "{err}");
    let err = run(&["set-url"]).await.unwrap_err();
    assert!(err.to_string().contains("No URL"), "{err}");
    // the names of deploy are asked for on a terminal
    assert!(Cli::try_parse_from(["kuiper", "deploy"]).is_ok());
    let err = run(&["login"]).await.unwrap_err();
    assert!(err.to_string().contains("No URL"), "{err}");
    let err = run(&["--url", "http://a/", "login"]).await.unwrap_err();
    assert!(err.to_string().contains("No token"), "{err}");
    Config::new(Url::parse("http://a/").unwrap(), None)
      .save(Some(path.clone()))
      .await
      .unwrap();
    let err = run(&["apps"]).await.unwrap_err();
    assert!(err.to_string().contains("Not logged in"), "{err}");
  }
}
