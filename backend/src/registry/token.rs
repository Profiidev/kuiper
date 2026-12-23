//! The token endpoint of the distribution token spec. Docker, podman and the kubelet send their
//! login here as HTTP Basic and get a short-lived token for the repositories they asked for.
//! Kuiper grants only what the login may do and leaves the rest out, as the spec says.
use aide::axum::ApiRouter;
use axum::{
  Json,
  extract::RawQuery,
  http::{HeaderValue, StatusCode, header},
  response::{IntoResponse, Response},
  routing::get,
};
use axum_extra::{
  TypedHeader,
  headers::{Authorization, authorization::Basic},
};
use std::time::Duration;

use base64::{Engine, prelude::BASE64_STANDARD};
use centaurus::{
  backend::{auth::permission::Permission, middleware::rate_limiter::RateLimiter},
  db::{init::Connection, tables::ConnectionExt},
  error::Result,
};
use chrono::Utc;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tracing::debug;
use uuid::Uuid;

use super::{Registry, RegistryState, TOKEN_LIFETIME, valid_repository, zot::Access};
use crate::{
  apps::{
    Kube,
    access::{AppCreate, Caller},
  },
  db::DBTrait,
  k8s::{crd::App, render::registry_secret, secrets},
};

/// Prefix of personal access tokens.
pub const TOKEN_PREFIX: &str = "kpr_";
/// Username prefix of the pull logins of apps: `app/<name>`.
pub const APP_USER_PREFIX: &str = "app/";

/// Scopes of one request beyond this are ignored, each one may read from the cluster.
pub const MAX_SCOPES: usize = 16;

/// Rate limited: the endpoint is public and checks logins. Looser than the login limit, every
/// pull fetches a token and all pods of a node pull from the address of the node.
pub fn router(rate_limiter: &mut RateLimiter) -> ApiRouter {
  ApiRouter::new()
    .route("/token", get(token))
    .layer(rate_limiter.create_limiter_with(Duration::from_millis(100), 100))
}

pub fn hash(token: &str) -> String {
  Sha256::digest(token.as_bytes())
    .iter()
    .map(|b| format!("{b:02x}"))
    .collect()
}

/// Who logged in.
pub enum Principal {
  User(Caller),
  /// The pods of an app, they may only pull its images.
  App(String),
}

impl Principal {
  fn subject(&self) -> String {
    match self {
      Principal::User(caller) => caller.user.to_string(),
      Principal::App(name) => format!("{APP_USER_PREFIX}{name}"),
    }
  }

  /// The actions of `wanted` this principal may do on a repository of `app`.
  pub fn allowed(&self, app: &App, wanted: &[String]) -> Vec<String> {
    let may: &[&str] = match self {
      Principal::User(caller) if caller.can_access(&app.spec.access) => &["pull", "push", "delete"],
      Principal::App(name) if *name == kube::ResourceExt::name_any(app) => &["pull"],
      _ => &[],
    };
    wanted
      .iter()
      .filter(|a| may.contains(&a.as_str()))
      .cloned()
      .collect()
  }

  /// The actions of `wanted` on the repository of an app that does not exist yet, reserved for
  /// `owner`: its owner may do everything, nobody else anything.
  pub fn allowed_reserved(&self, owner: Option<Uuid>, wanted: &[String]) -> Vec<String> {
    match self {
      Principal::User(caller) if owner == Some(caller.user) => wanted
        .iter()
        .filter(|a| matches!(a.as_str(), "pull" | "push" | "delete"))
        .cloned()
        .collect(),
      _ => vec![],
    }
  }
}

/// A requested scope, e.g. `repository:web/api:pull,push`.
#[derive(Debug, PartialEq)]
pub struct Scope {
  pub kind: String,
  pub name: String,
  pub actions: Vec<String>,
}

/// Merges scopes of the same repository and keeps the first [`MAX_SCOPES`].
pub fn limit_scopes(scopes: impl IntoIterator<Item = Scope>) -> Vec<Scope> {
  let mut out: Vec<Scope> = Vec::new();
  for scope in scopes {
    if let Some(known) = out
      .iter_mut()
      .find(|s| s.kind == scope.kind && s.name == scope.name)
    {
      for action in scope.actions {
        if !known.actions.contains(&action) {
          known.actions.push(action);
        }
      }
    } else if out.len() < MAX_SCOPES {
      out.push(scope);
    }
  }
  out
}

pub fn parse_scope(scope: &str) -> Option<Scope> {
  let (kind, rest) = scope.split_once(':')?;
  let (name, actions) = rest.rsplit_once(':')?;
  if name.is_empty() {
    return None;
  }
  Some(Scope {
    kind: kind.into(),
    name: name.into(),
    actions: actions
      .split(',')
      .filter(|a| !a.is_empty())
      .map(Into::into)
      .collect(),
  })
}

#[derive(Serialize)]
struct TokenResponse {
  token: String,
  access_token: String,
  expires_in: i64,
  issued_at: String,
}

fn unauthorized() -> Response {
  let mut res = (StatusCode::UNAUTHORIZED, "invalid credentials").into_response();
  res.headers_mut().insert(
    header::WWW_AUTHENTICATE,
    HeaderValue::from_static("Basic realm=\"kuiper\""),
  );
  res
}

async fn token(
  registry: RegistryState,
  db: Connection,
  kube: Kube,
  RawQuery(query): RawQuery,
  auth: Option<TypedHeader<Authorization<Basic>>>,
) -> Result<Response> {
  let registry = registry.get()?;
  let mut service = None;
  let mut scopes = Vec::new();
  for (key, value) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
    match key.as_ref() {
      "service" => service = Some(value.into_owned()),
      "scope" => scopes.extend(value.split(' ').filter_map(parse_scope)),
      _ => {}
    }
  }
  if service.as_deref().is_some_and(|s| s != registry.service()) {
    return Ok((StatusCode::BAD_REQUEST, "unknown service").into_response());
  }
  let Some(TypedHeader(Authorization(basic))) = auth else {
    return Ok(unauthorized());
  };
  let Some(principal) = login(
    &db,
    &kube,
    registry.host(),
    basic.username(),
    basic.password(),
  )
  .await?
  else {
    return Ok(unauthorized());
  };

  let mut access = Vec::new();
  let scopes = scopes
    .into_iter()
    .filter(|s| s.kind == "repository" && valid_repository(&s.name));
  for scope in limit_scopes(scopes) {
    let actions = match kube.app(&scope.name).await? {
      Some(app) => {
        let actions = principal.allowed(&app, &scope.actions);
        if actions.iter().any(|a| a == "push") {
          db.registry().add_repository(&scope.name).await?;
        }
        actions
      }
      None => {
        let owner = reservation(&db, registry, &principal, &scope).await?;
        principal.allowed_reserved(owner, &scope.actions)
      }
    };
    if actions.is_empty() {
      continue;
    }
    access.push(Access {
      kind: scope.kind,
      name: scope.name,
      actions,
    });
  }
  debug!("Registry token for {}: {access:?}", principal.subject());
  // RSA signing is CPU-bound, keep it off the async workers
  let (signer, subject) = (registry.clone(), principal.subject());
  let token = tokio::task::spawn_blocking(move || signer.sign(&subject, &access))
    .await
    .map_err(std::io::Error::other)??;
  Ok(
    Json(TokenResponse {
      access_token: token.clone(),
      token,
      expires_in: TOKEN_LIFETIME,
      issued_at: Utc::now().to_rfc3339(),
    })
    .into_response(),
  )
}

/// Who holds the repository of an app that does not exist yet. A push of a user who may create
/// apps reserves a free name, up to [`Registry::max_reservations`] names unless they are admin.
async fn reservation(
  db: &Connection,
  registry: &Registry,
  principal: &Principal,
  scope: &Scope,
) -> Result<Option<Uuid>> {
  let owner = db
    .registry()
    .repository(&scope.name)
    .await?
    .and_then(|r| r.owner);
  let Principal::User(caller) = principal else {
    return Ok(owner);
  };
  if owner.is_some() || !scope.actions.iter().any(|a| a == "push") {
    return Ok(owner);
  }
  let may_reserve = caller.admin
    || (db
      .group()
      .user_hash_permissions(caller.user, AppCreate::name())
      .await?
      && db.registry().count_reserved(caller.user).await? < registry.max_reservations());
  if may_reserve && db.registry().reserve(&scope.name, caller.user).await? {
    return Ok(Some(caller.user));
  }
  Ok(
    db.registry()
      .repository(&scope.name)
      .await?
      .and_then(|r| r.owner),
  )
}

/// The principal of a login, `None` if it is wrong.
async fn login(
  db: &Connection,
  kube: &Kube,
  host: &str,
  username: &str,
  password: &str,
) -> Result<Option<Principal>> {
  if password.starts_with(TOKEN_PREFIX) {
    let Some(token) = db.access_token().use_token(&hash(password)).await? else {
      return Ok(None);
    };
    return Ok(Some(Principal::User(
      Caller::load(db, token.user_id).await?,
    )));
  }
  // invalid names never reach the cluster
  let Some(name) = username
    .strip_prefix(APP_USER_PREFIX)
    .filter(|name| valid_repository(name))
  else {
    return Ok(None);
  };
  let Some(app) = kube.app(name).await? else {
    return Ok(None);
  };
  let values = secrets::read(kube.client()?, &app, &registry_secret(&app)).await?;
  let valid = values
    .get(secrets::DOCKER_CONFIG_KEY)
    .and_then(|config| pull_password(config, host))
    .is_some_and(|expected| secrets::token_matches(&expected, password));
  Ok(valid.then(|| Principal::App(name.into())))
}

/// The password for `host` in a docker config.
pub fn pull_password(config: &str, host: &str) -> Option<String> {
  let config: Value = serde_json::from_str(config).ok()?;
  let entry = &config["auths"][host];
  if let Some(password) = entry["password"].as_str() {
    return Some(password.into());
  }
  let decoded = BASE64_STANDARD.decode(entry["auth"].as_str()?).ok()?;
  let decoded = String::from_utf8(decoded).ok()?;
  decoded.split_once(':').map(|(_, p)| p.to_string())
}

#[cfg(test)]
mod test {
  use serde_json::json;

  use super::*;
  use crate::k8s::crd::Access as AppAccess;

  fn app(name: &str, users: Vec<Uuid>) -> App {
    let mut app: App = serde_json::from_value(json!({
      "apiVersion": "kuiper.profidev.io/v1alpha1",
      "kind": "App",
      "metadata": { "name": name },
      "spec": { "image": "nginx" }
    }))
    .unwrap();
    app.spec.access = AppAccess {
      users,
      ..Default::default()
    };
    app
  }

  fn caller(id: u128, admin: bool) -> Principal {
    Principal::User(Caller {
      user: Uuid::from_u128(id),
      groups: vec![],
      admin,
    })
  }

  fn all() -> Vec<String> {
    vec!["pull".into(), "push".into(), "delete".into(), "*".into()]
  }

  #[test]
  fn scopes_parse() {
    assert_eq!(
      parse_scope("repository:web:pull,push"),
      Some(Scope {
        kind: "repository".into(),
        name: "web".into(),
        actions: vec!["pull".into(), "push".into()],
      })
    );
    assert_eq!(parse_scope("repository::pull"), None);
    assert_eq!(parse_scope("garbage"), None);
  }

  #[test]
  fn members_get_full_access_others_nothing() {
    let web = app("web", vec![Uuid::from_u128(1)]);
    assert_eq!(
      caller(1, false).allowed(&web, &all()),
      ["pull", "push", "delete"]
    );
    assert!(caller(2, false).allowed(&web, &all()).is_empty());
    assert_eq!(caller(2, true).allowed(&web, &all()).len(), 3);
  }

  #[test]
  fn apps_may_only_pull_their_own() {
    let web = app("web", vec![]);
    assert_eq!(Principal::App("web".into()).allowed(&web, &all()), ["pull"]);
    assert!(
      Principal::App("other".into())
        .allowed(&web, &all())
        .is_empty()
    );
  }

  #[test]
  fn only_the_owner_may_use_a_reservation() {
    let owner = Some(Uuid::from_u128(1));
    assert_eq!(
      caller(1, false).allowed_reserved(owner, &all()),
      ["pull", "push", "delete"]
    );
    assert!(caller(2, false).allowed_reserved(owner, &all()).is_empty());
    // admins take a name over when they create the app, not by pushing into it
    assert!(caller(2, true).allowed_reserved(owner, &all()).is_empty());
    assert!(caller(1, false).allowed_reserved(None, &all()).is_empty());
    assert!(
      Principal::App("web".into())
        .allowed_reserved(owner, &all())
        .is_empty()
    );
  }

  #[test]
  fn pull_password_reads_both_forms() {
    let plain = json!({ "auths": { "r.io": { "username": "app/web", "password": "pw" } } });
    assert_eq!(
      pull_password(&plain.to_string(), "r.io").as_deref(),
      Some("pw")
    );
    let encoded = json!({ "auths": { "r.io": { "auth": BASE64_STANDARD.encode("app/web:pw2") } } });
    assert_eq!(
      pull_password(&encoded.to_string(), "r.io").as_deref(),
      Some("pw2")
    );
    assert_eq!(pull_password(&plain.to_string(), "other.io"), None);
  }

  #[test]
  fn hash_is_stable_hex() {
    assert_eq!(hash("a").len(), 64);
    assert_eq!(hash("a"), hash("a"));
    assert_ne!(hash("a"), hash("b"));
  }

  #[test]
  fn scopes_are_merged_and_capped() {
    let scope =
      |name: &str, actions: &str| parse_scope(&format!("repository:{name}:{actions}")).unwrap();
    let merged = limit_scopes([
      scope("web", "pull"),
      scope("web", "push,pull"),
      scope("api", "pull"),
    ]);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].actions, ["pull", "push"]);

    let many = limit_scopes((0..100).map(|i| scope(&format!("app{i}"), "pull")));
    assert_eq!(many.len(), MAX_SCOPES);
    assert_eq!(many.last().unwrap().name, format!("app{}", MAX_SCOPES - 1));
  }

  #[tokio::test]
  async fn reservations_are_capped_except_for_admins() {
    use centaurus::db::tables::ConnectionExt;

    use crate::{
      config::Config,
      db::test::{sqlite_db, user},
    };
    let (db, path) = sqlite_db().await;
    let key = path.with_extension("pem");
    let config = Config {
      registry_host: "registry.test".into(),
      registry_key_file: key.display().to_string(),
      registry_max_reservations: 2,
      ..Default::default()
    };
    let registry = crate::registry::state(&config, &db).await.unwrap();

    let member = user(&db, "member").await;
    let group = db.group().create_group("creators".into()).await.unwrap();
    db.group()
      .add_permissions_to_group(group, vec![AppCreate::name().into()])
      .await
      .unwrap();
    db.group()
      .add_users_to_group(group, vec![member])
      .await
      .unwrap();
    let as_member = Principal::User(Caller {
      user: member,
      groups: vec![group],
      admin: false,
    });
    let push = |name: &str| parse_scope(&format!("repository:{name}:push")).unwrap();
    let reserve = async |principal: &Principal, name: &str| {
      reservation(&db, &registry, principal, &push(name))
        .await
        .unwrap()
    };

    assert_eq!(reserve(&as_member, "one").await, Some(member));
    assert_eq!(reserve(&as_member, "two").await, Some(member));
    assert_eq!(reserve(&as_member, "three").await, None, "over the limit");
    assert_eq!(
      reserve(&as_member, "one").await,
      Some(member),
      "own names stay usable"
    );

    let admin = user(&db, "admin").await;
    let as_admin = Principal::User(Caller {
      user: admin,
      groups: vec![],
      admin: true,
    });
    for name in ["a1", "a2", "a3"] {
      assert_eq!(
        reserve(&as_admin, name).await,
        Some(admin),
        "admins have no limit"
      );
    }

    let outsider = user(&db, "outsider").await;
    let as_outsider = Principal::User(Caller {
      user: outsider,
      groups: vec![],
      admin: false,
    });
    assert_eq!(
      reserve(&as_outsider, "free").await,
      None,
      "needs app:create"
    );
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(key);
  }
}
