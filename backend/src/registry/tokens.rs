//! Personal access tokens: the registry login of users, never their password.
use aide::axum::{
  ApiRouter,
  routing::{delete_with, get_with, post_with, put_with},
};
use axum::{Json, extract::Path};
use centaurus::{backend::auth::jwt_auth::JwtAuth, bail, db::init::Connection, error::Result};
use chrono::{DateTime, FixedOffset, Utc};
use entity::access_token;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::token::{TOKEN_PREFIX, hash};
use crate::{
  apps::valid_name,
  db::{DBTrait, access_token::AppRule},
  k8s::secrets,
};

/// More rules than this are refused, a token for that many apps can as well be unrestricted.
const MAX_RULES: usize = 100;

pub fn router() -> ApiRouter {
  ApiRouter::new()
    .api_route("/", get_with(list, |op| op.id("listAccessTokens")))
    .api_route("/", post_with(create, |op| op.id("createAccessToken")))
    .api_route("/{id}", put_with(update, |op| op.id("updateAccessToken")))
    .api_route(
      "/{id}",
      delete_with(delete, |op| op.id("deleteAccessToken")),
    )
}

#[derive(Serialize, JsonSchema)]
struct TokenInfo {
  id: Uuid,
  name: String,
  created_at: DateTime<FixedOffset>,
  expires_at: Option<DateTime<FixedOffset>>,
  last_used_at: Option<DateTime<FixedOffset>>,
  /// The apps the token is limited to, everything its user may do if empty.
  rules: Option<Vec<AppRule>>,
}

impl TokenInfo {
  fn new(t: access_token::Model, rules: Vec<AppRule>) -> Self {
    Self {
      id: t.id,
      name: t.name,
      created_at: t.created_at,
      expires_at: t.expires_at,
      last_used_at: t.last_used_at,
      rules: t.restricted.then_some(rules),
    }
  }
}

async fn list(auth: JwtAuth, db: Connection) -> Result<Json<Vec<TokenInfo>>> {
  let mut tokens = db.access_token().list(auth.user_id).await?;
  tokens.sort_by_key(|(t, _)| std::cmp::Reverse(t.created_at));
  Ok(Json(
    tokens
      .into_iter()
      .map(|(t, rules)| TokenInfo::new(t, rules))
      .collect(),
  ))
}

fn check_rules(rules: Option<&[AppRule]>) -> Result<()> {
  let Some(rules) = rules else {
    return Ok(());
  };
  if rules.len() > MAX_RULES {
    bail!(BAD_REQUEST, "a token may have at most {MAX_RULES} rules");
  }
  for (i, rule) in rules.iter().enumerate() {
    if !valid_name(&rule.app) {
      bail!(BAD_REQUEST, "invalid app name in the rules");
    }
    if rules[..i].iter().any(|r| r.app == rule.app) {
      bail!(BAD_REQUEST, "an app may only have one rule");
    }
  }
  Ok(())
}

#[derive(Deserialize, JsonSchema)]
struct CreateTokenReq {
  name: String,
  /// The token stops working at this time, never if empty.
  expires_at: Option<DateTime<FixedOffset>>,
  /// Limits the token to these apps, unrestricted if empty.
  #[serde(default)]
  rules: Option<Vec<AppRule>>,
}

#[derive(Serialize, JsonSchema)]
struct CreateTokenRes {
  /// The token itself, only shown now.
  token: String,
  info: TokenInfo,
}

async fn create(
  auth: JwtAuth,
  db: Connection,
  Json(req): Json<CreateTokenReq>,
) -> Result<Json<CreateTokenRes>> {
  let name = req.name.trim();
  if name.is_empty() || name.len() > 100 {
    bail!(BAD_REQUEST, "the name must have 1 to 100 characters");
  }
  if req.expires_at.is_some_and(|exp| exp <= Utc::now()) {
    bail!(BAD_REQUEST, "the expiry must be in the future");
  }
  check_rules(req.rules.as_deref())?;
  let token = format!("{TOKEN_PREFIX}{}", secrets::random(40));
  let info = db
    .access_token()
    .create(
      auth.user_id,
      name.into(),
      hash(&token),
      req.expires_at,
      req.rules.as_deref(),
    )
    .await?;
  Ok(Json(CreateTokenRes {
    token,
    info: TokenInfo::new(info, req.rules.unwrap_or_default()),
  }))
}

#[derive(Deserialize, JsonSchema)]
struct UpdateTokenReq {
  /// Limits the token to these apps, unrestricted if empty.
  rules: Option<Vec<AppRule>>,
}

async fn update(
  auth: JwtAuth,
  db: Connection,
  Path(path): Path<TokenPath>,
  Json(req): Json<UpdateTokenReq>,
) -> Result<()> {
  check_rules(req.rules.as_deref())?;
  if !db
    .access_token()
    .set_rules(auth.user_id, path.id, req.rules.as_deref())
    .await?
  {
    bail!(NOT_FOUND, "token not found");
  }
  Ok(())
}

#[derive(Deserialize, JsonSchema)]
struct TokenPath {
  id: Uuid,
}

async fn delete(auth: JwtAuth, db: Connection, Path(path): Path<TokenPath>) -> Result<()> {
  if !db.access_token().delete(auth.user_id, path.id).await? {
    bail!(NOT_FOUND, "token not found");
  }
  Ok(())
}
