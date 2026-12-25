//! `kuiper deploy`: retag and push a local image, then create the app or redeploy it.
use std::{collections::BTreeMap, time::Duration};

use centaurus::{bail, error::Result, eyre::ContextCompat};
use clap::Args;

use crate::{
  api::{Api, Choice, Network, NewApp, Oidc, ProviderInfo},
  docker::{Docker, tag_of},
  registry::{Lookup, same_repository},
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
  /// Ingress provider of the host, `none` for no ingress. Only used when the app is created.
  #[arg(long, value_parser = parse_choice)]
  pub ingress: Option<Choice>,
  /// Cert provider of the host, `none` for no certificate.
  #[arg(long, value_parser = parse_choice)]
  pub cert: Option<Choice>,
  /// DNS provider of the host, `none` for no DNS record.
  #[arg(long, value_parser = parse_choice)]
  pub dns: Option<Choice>,
  /// Proxy the host's traffic, if the DNS provider supports it.
  #[arg(long)]
  pub proxied: Option<bool>,
  /// Add a database, from the given provider or the default one.
  #[arg(long, num_args = 0..=1, default_missing_value = "")]
  pub database: Option<String>,
  /// Add S3 storage, from the given provider or the default one.
  #[arg(long, num_args = 0..=1, default_missing_value = "")]
  pub storage: Option<String>,
  /// Add an OIDC login, from the given provider or the default one.
  #[arg(long, num_args = 0..=1, default_missing_value = "")]
  pub oidc: Option<String>,
  /// Group that may log in through OIDC, repeatable.
  #[arg(long)]
  pub oidc_group: Vec<String>,
  /// Email of a user that may log in through OIDC, repeatable.
  #[arg(long)]
  pub oidc_user: Vec<String>,
  /// Callback path of the app's own OIDC login, e.g. `/auth/callback`.
  #[arg(long)]
  pub oidc_redirect: Option<String>,
  /// Put a login in front of all hosts.
  #[arg(long)]
  pub forward_auth: bool,
  /// Add a network policy, from the given provider or the default one.
  #[arg(long, num_args = 0..=1, default_missing_value = "")]
  pub network: Option<String>,
  /// TCP port the app may reach on the internet, repeatable.
  #[arg(long)]
  pub egress_port: Vec<u16>,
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
      || self.ingress.is_some()
      || self.cert.is_some()
      || self.dns.is_some()
      || self.proxied.is_some()
      || self.database.is_some()
      || self.storage.is_some()
      || self.network.is_some()
      || !self.egress_port.is_empty()
      || self.wants_oidc()
  }

  fn wants_oidc(&self) -> bool {
    self.oidc.is_some()
      || !self.oidc_group.is_empty()
      || !self.oidc_user.is_empty()
      || self.oidc_redirect.is_some()
      || self.forward_auth
  }

  /// The app the flags describe.
  fn new_app(&self, name: String, image: String) -> NewApp {
    NewApp {
      name,
      image,
      port: self.port,
      host: self.host.clone(),
      replicas: self.replicas,
      env: self.env.iter().cloned().collect::<BTreeMap<_, _>>(),
      secrets: self.secrets.iter().cloned().collect(),
      ingress: self.ingress.clone().unwrap_or_default(),
      cert: self.cert.clone().unwrap_or_default(),
      dns: self.dns.clone().unwrap_or_default(),
      proxied: self.proxied,
      database: self.database.as_deref().map(named),
      storage: self.storage.as_deref().map(named),
      oidc: self.wants_oidc().then(|| Oidc {
        provider: named(self.oidc.as_deref().unwrap_or_default()),
        groups: self.oidc_group.clone(),
        users: self.oidc_user.clone(),
        redirect_path: self.oidc_redirect.clone(),
        forward_auth: self.forward_auth,
      }),
      network: (self.network.is_some() || !self.egress_port.is_empty()).then(|| Network {
        provider: named(self.network.as_deref().unwrap_or_default()),
        egress_ports: self.egress_port.clone(),
      }),
    }
  }
}

fn parse_choice(s: &str) -> std::result::Result<Choice, String> {
  Ok(if s == "none" {
    Choice::Off
  } else {
    Choice::Named(s.into())
  })
}

/// A provider flag without a value picks the default one.
fn named(s: &str) -> Choice {
  if s.is_empty() {
    Choice::Default
  } else {
    Choice::Named(s.into())
  }
}

/// Select items for the ready providers of `kind`, the default one first.
fn options(providers: &[ProviderInfo], kind: &str, none: bool) -> Vec<(Choice, String)> {
  let mut ready: Vec<_> = providers
    .iter()
    .filter(|p| p.kind == kind && p.ready)
    .collect();
  ready.sort_by_key(|p| !p.default);
  let mut out: Vec<_> = ready
    .into_iter()
    .map(|p| {
      if p.default {
        (Choice::Default, format!("{} (default)", p.name))
      } else {
        (Choice::Named(p.name.clone()), p.name.clone())
      }
    })
    .collect();
  if none && !out.is_empty() {
    out.push((Choice::Off, "None".into()));
  }
  out
}

/// Asks for a provider of `kind`, `None` if there is no ready one to pick.
fn pick(
  prompt: &str,
  providers: &[ProviderInfo],
  kind: &str,
  none: bool,
) -> Result<Option<Choice>> {
  let items: Vec<_> = options(providers, kind, none)
    .into_iter()
    .map(|(c, label)| (c, label, ""))
    .collect();
  if items.is_empty() {
    return Ok(None);
  }
  Ok(Some(cliclack::select(prompt).items(&items).interact()?))
}

/// The provider a choice ends up with.
fn chosen_provider<'a>(
  providers: &'a [ProviderInfo],
  kind: &str,
  choice: &Choice,
) -> Option<&'a ProviderInfo> {
  providers.iter().find(|p| {
    p.kind == kind
      && match choice {
        Choice::Default => p.default,
        Choice::Off => false,
        Choice::Named(name) => &p.name == name,
      }
  })
}

fn comma_list(s: &str) -> Vec<String> {
  s.split(',')
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(Into::into)
    .collect()
}

fn ask_list(
  prompt: &str,
  hint: &str,
  check: impl Fn(&[String]) -> std::result::Result<(), &'static str> + 'static,
) -> Result<Vec<String>> {
  let input: String = cliclack::input(prompt)
    .placeholder(&format!("comma separated, {hint}"))
    .required(false)
    .validate(move |s: &String| check(&comma_list(s)))
    .interact()?;
  Ok(comma_list(&input))
}

/// A hostname as the server takes it: lowercase DNS labels with at least one dot.
fn valid_host(host: &str) -> bool {
  host.contains('.')
    && host.split('.').all(|label| {
      !label.is_empty()
        && label
          .chars()
          .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !label.starts_with('-')
        && !label.ends_with('-')
    })
}

/// The checks the server would fail the app with later.
fn check(app: &NewApp) -> Result<()> {
  if let Some(oidc) = &app.oidc
    && oidc.groups.is_empty()
    && oidc.users.is_empty()
  {
    bail!("OIDC needs at least one group (--oidc-group) or user (--oidc-user) allowed to log in");
  }
  Ok(())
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

const EXPOSE: &str = "expose";
const ENV: &str = "env";
const DATABASE: &str = "DatabaseProvider";
const STORAGE: &str = "StorageProvider";
const OIDC: &str = "OidcProvider";
const NETWORK: &str = "NetworkPolicyProvider";

/// Asks what to set up beyond the flags, then only for the settings of the chosen parts.
fn ask_missing(
  app: &mut NewApp,
  args: &DeployArgs,
  providers: &[ProviderInfo],
  exposed: Option<u16>,
) -> Result<()> {
  let ready = |kind| !options(providers, kind, false).is_empty();
  let open: Vec<_> = [
    (
      EXPOSE,
      "Expose",
      "port, host, ingress, cert and DNS",
      app.port.is_none() || app.host.is_none(),
    ),
    (ENV, "Environment variables", "", args.env.is_empty()),
    (
      DATABASE,
      "Database",
      "",
      app.database.is_none() && ready(DATABASE),
    ),
    (
      STORAGE,
      "S3 storage",
      "",
      app.storage.is_none() && ready(STORAGE),
    ),
    (OIDC, "OIDC login", "", app.oidc.is_none() && ready(OIDC)),
    (
      NETWORK,
      "Network policy",
      "",
      app.network.is_none() && ready(NETWORK),
    ),
  ]
  .into_iter()
  .filter(|item| item.3)
  .map(|(key, label, hint, _)| (key, label, hint))
  .collect();
  let chosen = if open.is_empty() {
    Vec::new()
  } else {
    cliclack::multiselect("What to set up")
      .items(&open)
      .required(false)
      .interact()?
  };
  let picked = |key| chosen.contains(&key);

  if picked(EXPOSE) {
    if app.port.is_none() {
      // the placeholder is what an empty answer gives: the image's EXPOSE port
      let placeholder = exposed.map_or_else(|| "e.g. 8080".into(), |p| p.to_string());
      let port: String = cliclack::input("Port the app listens on")
        .placeholder(&placeholder)
        .required(exposed.is_none())
        .validate(move |s: &String| {
          if (s.is_empty() && exposed.is_some()) || s.parse::<u16>().is_ok_and(|p| p > 0) {
            Ok(())
          } else {
            Err("Enter a port from 1 to 65535")
          }
        })
        .interact()?;
      app.port = port.parse().ok().or(exposed);
    }
    if app.host.is_none() {
      let host: String = cliclack::input("Hostname to expose it on")
        .placeholder("none, only inside the cluster")
        .required(false)
        .validate(|s: &String| {
          if s.is_empty() || valid_host(s) {
            Ok(())
          } else {
            Err("Enter a lowercase hostname like app.example.com")
          }
        })
        .interact()?;
      app.host = Some(host).filter(|h| !h.is_empty());
    }
  }
  if app.host.is_some() {
    for (flag, field, prompt, kind) in [
      (
        &args.ingress,
        &mut app.ingress,
        "Ingress provider",
        "IngressProvider",
      ),
      (&args.cert, &mut app.cert, "Cert provider", "CertProvider"),
      (&args.dns, &mut app.dns, "DNS provider", "DnsProvider"),
    ] {
      if flag.is_none()
        && let Some(choice) = pick(prompt, providers, kind, true)?
      {
        *field = choice;
      }
    }
    if args.proxied.is_none()
      && let Some(dns) = chosen_provider(providers, "DnsProvider", &app.dns)
      && dns.proxy
    {
      app.proxied = Some(
        cliclack::confirm("Proxy the traffic through the DNS provider?")
          .initial_value(dns.proxied.unwrap_or(false))
          .interact()?,
      );
    }
  }
  if picked(ENV) {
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
  // each integration asks its settings right after its provider
  for kind in [DATABASE, STORAGE, OIDC, NETWORK] {
    if picked(kind) {
      let prompt = match kind {
        DATABASE => "Database provider",
        STORAGE => "S3 storage provider",
        OIDC => "OIDC provider",
        _ => "Network policy provider",
      };
      let provider = pick(prompt, providers, kind, false)?.unwrap_or_default();
      match kind {
        DATABASE => app.database = Some(provider),
        STORAGE => app.storage = Some(provider),
        OIDC => {
          app.oidc = Some(Oidc {
            provider,
            ..Default::default()
          })
        }
        _ => {
          app.network = Some(Network {
            provider,
            ..Default::default()
          })
        }
      }
    }
    match kind {
      OIDC => ask_oidc(app, args)?,
      NETWORK => ask_network(app, args)?,
      _ => {}
    }
  }
  Ok(())
}

fn ask_oidc(app: &mut NewApp, args: &DeployArgs) -> Result<()> {
  let has_host = app.host.is_some();
  let Some(oidc) = &mut app.oidc else {
    return Ok(());
  };
  if args.oidc_group.is_empty() {
    oidc.groups = ask_list("Groups that may log in", "empty for none", |_| Ok(()))?;
  }
  if args.oidc_user.is_empty() {
    // someone has to be able to log in, asked here instead of failing at the end
    let need_one = oidc.groups.is_empty();
    oidc.users = ask_list(
      "Emails of users that may log in",
      if need_one {
        "at least one without groups"
      } else {
        "empty for none"
      },
      move |users| {
        if users.is_empty() && need_one {
          Err("Enter at least one user, no group may log in")
        } else if users.iter().any(|u| !u.contains('@')) {
          Err("Enter emails, e.g. me@example.com")
        } else {
          Ok(())
        }
      },
    )?;
  }
  if args.oidc_redirect.is_none() {
    let path: String = cliclack::input("Callback path of the app's own OIDC login")
      .placeholder("none, e.g. /auth/callback")
      .required(false)
      .validate(|s: &String| {
        if s.is_empty() || s.starts_with('/') {
          Ok(())
        } else {
          Err("The path starts with /")
        }
      })
      .interact()?;
    oidc.redirect_path = Some(path).filter(|p| !p.is_empty());
  }
  if !args.forward_auth && has_host {
    // without its own OIDC login the app is only protected by the login in front of it
    oidc.forward_auth = cliclack::confirm("Put a login in front of the host?")
      .initial_value(oidc.redirect_path.is_none())
      .interact()?;
  }
  Ok(())
}

fn ask_network(app: &mut NewApp, args: &DeployArgs) -> Result<()> {
  let Some(network) = &mut app.network else {
    return Ok(());
  };
  if !args.egress_port.is_empty() {
    return Ok(());
  }
  let ports: String = cliclack::input("Extra TCP ports the app may reach on the internet")
    .placeholder("comma separated, empty for none")
    .required(false)
    .validate(|s: &String| {
      if comma_list(s)
        .iter()
        .all(|p| p.parse::<u16>().is_ok_and(|p| p > 0))
      {
        Ok(())
      } else {
        Err("Enter ports from 1 to 65535")
      }
    })
    .interact()?;
  network.egress_ports = comma_list(&ports)
    .iter()
    .filter_map(|p| p.parse().ok())
    .collect();
  Ok(())
}

/// Where the image comes from.
#[derive(Debug, PartialEq)]
pub enum Source {
  /// Anyone may pull it, the app uses it pinned to this digest reference.
  Public(String),
  /// Only on this machine, it is pushed to the built-in registry.
  Local,
}

/// Public images are used as they are, pinned to a digest: the one of the local image if it was
/// pulled from there and is still public, else the current one of the tag. Images built here are
/// pushed.
async fn source(docker: &Docker, lookup: &Lookup, image: &str) -> Result<Source> {
  let name = image.split('@').next().unwrap_or(image);
  let Some(local) = docker.repo_digests(image).await else {
    return match lookup.public_digest(image).await {
      Some(digest) => Ok(Source::Public(format!("{name}@{digest}"))),
      None => {
        bail!("No local image {image}, and no public one anyone may pull");
      }
    };
  };
  for pulled in local {
    if same_repository(&pulled, image)
      && let Some(digest) = lookup.public_digest(&pulled).await
    {
      return Ok(Source::Public(format!("{name}@{digest}")));
    }
  }
  Ok(Source::Local)
}

pub async fn deploy(
  api: &Api,
  docker: &Docker,
  lookup: &Lookup,
  token: &str,
  ui: Ui,
  args: DeployArgs,
  interval: Duration,
) -> Result<()> {
  let app = match args.app.clone() {
    Some(app) => app,
    None if ui.tty => cliclack::input("Name of the app")
      .placeholder("e.g. my-app")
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
  let mut given = args.image.clone();
  let (image, source) = loop {
    let image = match given.take() {
      Some(image) => image,
      None if ui.tty => cliclack::input("Image to deploy, local or public")
        .placeholder("e.g. my-app:latest")
        .interact()?,
      None => {
        bail!("No image given");
      }
    };
    // checked right away, so a typo does not throw away the answers that follow
    let step = ui.step(format!("Looking up {image}"));
    match source(docker, lookup, &image).await {
      Ok(source) => {
        step.done(match &source {
          Source::Public(pinned) => format!("Public image, deploying {pinned}"),
          Source::Local => format!("Local image {image}"),
        });
        break (image, source);
      }
      Err(e) if ui.tty => step.fail(&e),
      Err(e) => {
        step.fail(&e);
        return Err(e);
      }
    }
  };
  // local images go to the built-in registry first
  let push = match &source {
    Source::Local => {
      let registry = api
        .registry_host()
        .await?
        .context("The registry of this Kuiper instance is disabled")?;
      let tag = args
        .tag
        .clone()
        .unwrap_or_else(|| tag_of(&image).to_string());
      let target = format!("{registry}/{app}:{tag}");
      Some((registry, tag, target))
    }
    Source::Public(_) => {
      if args.tag.is_some() {
        ui.warn("--tag only names pushed images, a public image is used as it is.");
      }
      None
    }
  };
  let deployed = match (&source, &push) {
    (Source::Public(pinned), _) => pinned.clone(),
    (_, Some((_, _, target))) => target.clone(),
    _ => unreachable!(),
  };
  let existing = api.app(&app).await?;

  let new_app = if existing.is_none() {
    let mut app = args.new_app(app.clone(), deployed.clone());
    if ui.tty {
      let providers = api.providers().await?.unwrap_or_else(|| {
        ui.warn("This login may not list the providers, the server defaults apply.");
        Vec::new()
      });
      // the port of the image's EXPOSE, so Expose needs no typing
      let exposed = match &source {
        Source::Public(pinned) => lookup.exposed_ports(pinned).await,
        Source::Local => docker.exposed_ports(&image).await,
      };
      let port = exposed.and_then(|ports| ports.first().copied());
      ask_missing(&mut app, &args, &providers, port)?;
    }
    check(&app)?;
    Some(app)
  } else {
    if args.has_spec() {
      ui.warn("The app exists, its settings stay as they are, change them in the UI.");
    }
    None
  };

  if let Some((registry, _, target)) = &push {
    ui.task(
      format!("Pushing {image} as {target}"),
      format!("Pushed {target}"),
      docker.push(registry, token, &image, target),
    )
    .await?;
  }

  // what the wait looks for: a newer redeploy request or the new image
  let (before, image_change) = match (&existing, &new_app) {
    (Some(details), _) if push.is_none() && details.spec["image"] != deployed.as_str() => {
      ui.task(
        format!("Updating the image of {app}"),
        format!("{app} uses {deployed}"),
        api.set_image(&app, &deployed),
      )
      .await?;
      (None, Some(deployed.as_str()))
    }
    (Some(details), _) => {
      let tag = push.as_ref().map(|(_, tag, _)| tag.as_str());
      ui.task(
        format!("Redeploying {app}"),
        format!("Redeploy of {app} requested"),
        api.redeploy(&app, tag),
      )
      .await?;
      (Some(details.status.redeploy_at.clone()), None)
    }
    (None, Some(new)) => {
      ui.task(
        format!("Creating {app}"),
        format!("Created {app}"),
        api.create_app(new),
      )
      .await?;
      (None, None)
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
  match wait_ready(api, &app, before, image_change, &step, interval, timeout).await {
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
    // Docker Hub is the mock server too
    let lookup = crate::registry::test::lookup(Some(server.address().to_string()));
    deploy(
      &api,
      docker,
      &lookup,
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
    // only looked up, nothing tagged or pushed
    assert!(
      log(dir.path())
        .iter()
        .all(|l| l.starts_with("image inspect"))
    );
  }

  fn provider(kind: &str, name: &str, default: bool, ready: bool) -> ProviderInfo {
    ProviderInfo {
      kind: kind.into(),
      name: name.into(),
      default,
      proxy: false,
      proxied: None,
      ready,
    }
  }

  #[test]
  fn provider_options() {
    let providers = [
      provider("DnsProvider", "a", false, true),
      provider("DnsProvider", "down", false, false),
      provider("DnsProvider", "cf", true, true),
      provider(DATABASE, "pg", false, false),
    ];
    let labels = |none| options(&providers, "DnsProvider", none);
    assert_eq!(
      labels(true),
      [
        (Choice::Default, "cf (default)".into()),
        (Choice::Named("a".into()), "a".into()),
        (Choice::Off, "None".into()),
      ]
    );
    assert_eq!(labels(false).len(), 2);
    // nothing ready, nothing to ask
    assert!(options(&providers, DATABASE, true).is_empty());
    assert_eq!(
      chosen_provider(&providers, "DnsProvider", &Choice::Default)
        .unwrap()
        .name,
      "cf"
    );
    assert!(chosen_provider(&providers, "DnsProvider", &Choice::Off).is_none());
    assert_eq!(comma_list(" a, ,b "), ["a", "b"]);
    for host in ["app.example.com", "a-1.b.io"] {
      assert!(valid_host(host), "{host}");
    }
    for host in ["app", "App.com", "a..b", "-a.com", "a_b.com", ""] {
      assert!(!valid_host(host), "{host}");
    }
  }

  #[derive(clap::Parser)]
  struct Flags {
    #[command(flatten)]
    args: DeployArgs,
  }

  fn flags(list: &[&str]) -> DeployArgs {
    use clap::Parser;
    Flags::try_parse_from([&["deploy", "web", "img"], list].concat())
      .unwrap()
      .args
  }

  #[test]
  fn provider_flags() {
    let app = flags(&[
      "--port",
      "80",
      "--host",
      "web.example.com",
      "--ingress",
      "traefik",
      "--cert",
      "none",
      "--proxied",
      "false",
      "--database",
      "--storage",
      "minio",
      "--oidc-group",
      "Web",
      "--egress-port",
      "5432",
    ])
    .new_app("web".into(), "i".into());
    assert_eq!(app.ingress, Choice::Named("traefik".into()));
    assert_eq!(app.cert, Choice::Off);
    assert_eq!(app.dns, Choice::Default);
    assert_eq!(app.proxied, Some(false));
    assert_eq!(app.database, Some(Choice::Default));
    assert_eq!(app.storage, Some(Choice::Named("minio".into())));
    // a group alone asks for OIDC, egress ports for a network policy
    let oidc = app.oidc.as_ref().unwrap();
    assert_eq!(
      (&oidc.provider, &oidc.groups[..]),
      (&Choice::Default, &["Web".to_string()][..])
    );
    assert_eq!(app.network.as_ref().unwrap().egress_ports, [5432]);
    assert!(check(&app).is_ok());

    let plain = flags(&[]);
    assert!(!plain.has_spec());
    let app = plain.new_app("web".into(), "i".into());
    assert_eq!((app.database, app.oidc, app.network), (None, None, None));
    assert!(flags(&["--forward-auth"]).has_spec());
    let err = check(&flags(&["--oidc", "positron"]).new_app("web".into(), "i".into())).unwrap_err();
    assert!(err.to_string().contains("--oidc-group"), "{err}");
  }

  #[tokio::test]
  async fn creates_with_providers_and_checks_oidc() {
    let server = MockServer::start().await;
    registry(&server, Some("r.io")).await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(404))
      .up_to_n_times(1)
      .mount(&server)
      .await;
    Mock::given(method("POST"))
      .and(path("/api/apps"))
      .respond_with(ResponseTemplate::new(200))
      .expect(1)
      .mount(&server)
      .await;
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    let mut args = flags(&[
      "--port",
      "80",
      "--host",
      "web.example.com",
      "--dns",
      "none",
      "--database",
      "pg",
      "--no-wait",
    ]);
    args.image = Some("local:v1".into());
    run(&server, &docker, args).await.unwrap();
    let create = server
      .received_requests()
      .await
      .unwrap()
      .into_iter()
      .find(|r| r.method.as_str() == "POST")
      .unwrap();
    let body: Value = serde_json::from_slice(&create.body).unwrap();
    assert_eq!(body["spec"]["hosts"][0]["dns"], Value::Null);
    assert_eq!(body["spec"]["database"], json!({ "provider": "pg" }));

    // OIDC without anyone to log in fails before anything is pushed
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    let mut args = flags(&["--oidc"]);
    args.app = Some("other".into());
    let err = run(&server, &docker, args).await.unwrap_err();
    assert!(err.to_string().contains("OIDC"), "{err}");
    // only looked up, nothing tagged or pushed
    assert!(
      log(dir.path())
        .iter()
        .all(|l| l.starts_with("image inspect"))
    );
  }

  /// `text` with the names `sha256:pub`, `sha256:old` and `sha256:gone` as real digests.
  fn real(text: &str) -> String {
    let mut text = text.to_string();
    for name in ["pub", "old", "gone"] {
      text = text.replace(
        &format!("sha256:{name}"),
        &crate::registry::test::digest(name.as_bytes()),
      );
    }
    text
  }

  /// Docker Hub, on the mock server, has `traefik/whoami:v1` with digest `sha256:pub`, and the
  /// older `sha256:old`.
  async fn hub(server: &MockServer) {
    for (reference, digest) in [
      ("v1", "sha256:pub"),
      ("sha256:pub", "sha256:pub"),
      ("sha256:old", "sha256:old"),
    ] {
      let (reference, digest) = (real(reference), real(digest));
      Mock::given(method("HEAD"))
        .and(path(format!("/v2/traefik/whoami/manifests/{reference}")))
        .respond_with(
          ResponseTemplate::new(200).insert_header("docker-content-digest", digest.as_str()),
        )
        .mount(server)
        .await;
    }
  }

  #[tokio::test]
  async fn sources_of_images() {
    let server = MockServer::start().await;
    hub(&server).await;
    let lookup = crate::registry::test::lookup(Some(server.address().to_string()));
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    let pinned = Source::Public(real("traefik/whoami:v1@sha256:pub"));
    let digests = dir.path().join("digests");

    // pulled from the hub and unchanged
    std::fs::write(&digests, real(r#"["traefik/whoami@sha256:pub"]"#)).unwrap();
    assert_eq!(
      source(&docker, &lookup, "traefik/whoami:v1").await.unwrap(),
      pinned
    );
    // pulled before the tag moved on
    std::fs::write(&digests, real(r#"["traefik/whoami@sha256:old"]"#)).unwrap();
    assert_eq!(
      source(&docker, &lookup, "traefik/whoami:v1").await.unwrap(),
      Source::Public(real("traefik/whoami:v1@sha256:old"))
    );
    // pushed elsewhere only, or gone from the hub
    std::fs::write(
      &digests,
      real(r#"["r.io/whoami@sha256:pub", "traefik/whoami@sha256:gone"]"#),
    )
    .unwrap();
    assert_eq!(
      source(&docker, &lookup, "traefik/whoami:v1").await.unwrap(),
      Source::Local
    );
    // built locally under the same name
    std::fs::write(&digests, "[]").unwrap();
    assert_eq!(
      source(&docker, &lookup, "traefik/whoami:v1").await.unwrap(),
      Source::Local
    );
    assert_eq!(
      source(&docker, &lookup, "mine:v1").await.unwrap(),
      Source::Local
    );
    // only public
    std::fs::remove_file(&digests).unwrap();
    assert_eq!(
      source(&docker, &lookup, "traefik/whoami:v1").await.unwrap(),
      pinned
    );
    let err = source(&docker, &lookup, "treafik/whoami")
      .await
      .unwrap_err();
    assert!(
      err.to_string().contains("No local image treafik/whoami"),
      "{err}"
    );
  }

  #[tokio::test]
  async fn public_images_are_used_without_a_push() {
    let server = MockServer::start().await;
    hub(&server).await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(404))
      .mount(&server)
      .await;
    Mock::given(method("POST"))
      .and(path("/api/apps"))
      .and(body_json(json!({
        "name": "web",
        "spec": { "image": real("traefik/whoami:v1@sha256:pub"), "env": {} },
        "secrets": {},
      })))
      .respond_with(ResponseTemplate::new(200))
      .expect(1)
      .mount(&server)
      .await;
    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    std::fs::remove_file(dir.path().join("digests")).unwrap();
    let mut args = args("web", "traefik/whoami:v1");
    args.no_wait = true;
    // no registry info mocked: a public image does not need the built-in registry
    run(&server, &docker, args).await.unwrap();
    assert!(
      log(dir.path())
        .iter()
        .all(|l| l.starts_with("image inspect"))
    );
  }

  #[tokio::test]
  async fn existing_apps_get_the_public_image() {
    let server = MockServer::start().await;
    hub(&server).await;
    let pinned = &real("traefik/whoami:v1@sha256:pub");
    // the same image only asks for a redeploy
    Mock::given(method("GET"))
      .and(path("/api/apps/same"))
      .respond_with(
        ResponseTemplate::new(200).set_body_json(json!({ "spec": { "image": pinned } })),
      )
      .mount(&server)
      .await;
    Mock::given(method("POST"))
      .and(path("/api/webhook/same"))
      .and(body_json(json!({})))
      .respond_with(ResponseTemplate::new(202))
      .expect(1)
      .mount(&server)
      .await;
    // another one changes the spec, the wait wants the new image
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({
        "spec": { "image": "old", "replicas": 2 },
        "status": { "image": "old", "conditions": [serde_json::from_str::<Value>(READY).unwrap()] },
      })))
      .up_to_n_times(3)
      .mount(&server)
      .await;
    Mock::given(method("PUT"))
      .and(path("/api/apps/web"))
      .and(body_json(
        json!({ "spec": { "image": pinned, "replicas": 2 } }),
      ))
      .respond_with(ResponseTemplate::new(200))
      .expect(1)
      .mount(&server)
      .await;
    Mock::given(method("GET"))
      .and(path("/api/apps/web"))
      .respond_with(ResponseTemplate::new(200).set_body_json(json!({
        "spec": { "image": pinned },
        "status": { "image": pinned, "conditions": [serde_json::from_str::<Value>(READY).unwrap()] },
      })))
      .mount(&server)
      .await;

    let dir = tempfile::tempdir().unwrap();
    let docker = fake(dir.path(), "none");
    std::fs::remove_file(dir.path().join("digests")).unwrap();
    let mut same = args("same", "traefik/whoami:v1");
    same.no_wait = true;
    run(&server, &docker, same).await.unwrap();
    run(&server, &docker, args("web", "traefik/whoami:v1"))
      .await
      .unwrap();
    assert!(
      log(dir.path())
        .iter()
        .all(|l| l.starts_with("image inspect"))
    );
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
