//! Browser login of the CLI: the logged in frontend asks for a one-time code and hands it to the
//! CLI on localhost, the CLI exchanges it for an unrestricted access token.
use std::{
  collections::HashMap,
  sync::{Arc, Mutex},
  time::{Duration, Instant},
};

use aide::{
  OperationIo,
  axum::{
    ApiRouter,
    routing::{post_with, put_with},
  },
};
use axum::{
  Extension, Json,
  extract::{FromRequestParts, Query},
};
use centaurus::{
  backend::{auth::jwt_auth::JwtAuth, middleware::rate_limiter::RateLimiter},
  bail,
  db::init::Connection,
  error::Result,
};
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
  config::Config,
  db::DBTrait,
  registry::token::{hash, new_token},
};

const CODE_TTL: Duration = Duration::from_secs(300);

type Codes = Arc<Mutex<HashMap<Uuid, (Instant, Uuid)>>>;

pub fn router(rate_limiter: &mut RateLimiter) -> ApiRouter {
  ApiRouter::new()
    .api_route("/", put_with(get_token, |op| op.id("getCliToken")))
    .layer(rate_limiter.create_limiter())
    .api_route("/", post_with(new_code, |op| op.id("newCliCode")))
}

pub fn state(router: ApiRouter) -> ApiRouter {
  router.layer(Extension(CliState::default()))
}

#[derive(Clone, Default, FromRequestParts, OperationIo)]
#[from_request(via(Extension))]
struct CliState {
  codes: Codes,
}

/// Consume a login code, returning the user it was issued for. A code works once, also for
/// concurrent requests.
fn take_code(codes: &Codes, code: &Uuid) -> Result<Uuid> {
  let mut codes = codes.lock().unwrap();
  // drop stale codes here, no cleanup task needed
  codes.retain(|_, (issued, _)| issued.elapsed() <= CODE_TTL);
  let Some((_, user)) = codes.remove(code) else {
    bail!(BAD_REQUEST, "invalid code");
  };
  Ok(user)
}

#[derive(Serialize, JsonSchema)]
struct CodeResponse {
  code: Uuid,
}

async fn new_code(auth: JwtAuth, state: CliState) -> Json<CodeResponse> {
  let code = Uuid::new_v4();
  state
    .codes
    .lock()
    .unwrap()
    .insert(code, (Instant::now(), auth.user_id));
  Json(CodeResponse { code })
}

#[derive(Deserialize, JsonSchema)]
struct TokenReq {
  code: Uuid,
}

/// The access token, it expires after `CLI_TOKEN_DAYS`.
async fn get_token(
  Query(req): Query<TokenReq>,
  state: CliState,
  db: Connection,
  config: Config,
) -> Result<String> {
  let user = take_code(&state.codes, &req.code)?;
  let now = Utc::now();
  let lifetime = chrono::Duration::days(config.cli_token_days.into());
  let Some(exp) = now.checked_add_signed(lifetime) else {
    bail!(INTERNAL_SERVER_ERROR, "failed to create the token");
  };
  let token = new_token();
  db.access_token()
    .create(
      user,
      format!("CLI-{}", now.to_rfc3339()),
      hash(&token),
      Some(exp.fixed_offset()),
      None,
    )
    .await?;
  Ok(token)
}

#[cfg(test)]
mod test {
  use http::StatusCode;

  use super::*;

  #[test]
  fn codes_work_once() {
    let codes = Codes::default();
    let (code, user) = (Uuid::new_v4(), Uuid::new_v4());
    codes.lock().unwrap().insert(code, (Instant::now(), user));
    assert_eq!(take_code(&codes, &code).unwrap(), user);
    let err = take_code(&codes, &code).unwrap_err();
    assert_eq!(err.status, StatusCode::BAD_REQUEST);
  }

  #[test]
  fn unknown_and_expired_codes_fail() {
    let codes = Codes::default();
    assert!(take_code(&codes, &Uuid::new_v4()).is_err());

    let code = Uuid::new_v4();
    let issued = Instant::now() - CODE_TTL - Duration::from_secs(1);
    codes.lock().unwrap().insert(code, (issued, Uuid::new_v4()));
    assert!(take_code(&codes, &code).is_err());
    assert!(codes.lock().unwrap().is_empty());
  }
}
