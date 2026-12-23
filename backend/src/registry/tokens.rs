//! Personal access tokens: the registry login of users, never their password.
use aide::axum::{
  ApiRouter,
  routing::{delete_with, get_with, post_with},
};
use axum::{Json, extract::Path};
use centaurus::{backend::auth::jwt_auth::JwtAuth, bail, db::init::Connection, error::Result};
use chrono::{DateTime, FixedOffset, Utc};
use entity::access_token;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::token::{TOKEN_PREFIX, hash};
use crate::{db::DBTrait, k8s::secrets};

pub fn router() -> ApiRouter {
  ApiRouter::new()
    .api_route("/", get_with(list, |op| op.id("listAccessTokens")))
    .api_route("/", post_with(create, |op| op.id("createAccessToken")))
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
}

impl From<access_token::Model> for TokenInfo {
  fn from(t: access_token::Model) -> Self {
    Self {
      id: t.id,
      name: t.name,
      created_at: t.created_at,
      expires_at: t.expires_at,
      last_used_at: t.last_used_at,
    }
  }
}

async fn list(auth: JwtAuth, db: Connection) -> Result<Json<Vec<TokenInfo>>> {
  let mut tokens = db.access_token().list(auth.user_id).await?;
  tokens.sort_by_key(|t| std::cmp::Reverse(t.created_at));
  Ok(Json(tokens.into_iter().map(Into::into).collect()))
}

#[derive(Deserialize, JsonSchema)]
struct CreateTokenReq {
  name: String,
  /// The token stops working at this time, never if empty.
  expires_at: Option<DateTime<FixedOffset>>,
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
  let token = format!("{TOKEN_PREFIX}{}", secrets::random(40));
  let info = db
    .access_token()
    .create(auth.user_id, name.into(), hash(&token), req.expires_at)
    .await?;
  Ok(Json(CreateTokenRes {
    token,
    info: info.into(),
  }))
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
