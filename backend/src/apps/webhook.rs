//! Redeploy trigger for CI: `POST /api/webhook/{name}` with
//! `Authorization: Bearer <token>`. The operator then resolves the digest of the image and only
//! rolls the pods when it changed.
use aide::axum::{ApiRouter, routing::post_with};
use axum::extract::Path;
use axum_extra::{
  TypedHeader,
  headers::{Authorization, authorization::Bearer},
};
use centaurus::{backend::middleware::rate_limiter::RateLimiter, bail, error::Result};
use http::StatusCode;
use kube::ResourceExt;

use super::{AppPath, Kube, annotate, valid_name};
use crate::k8s::{REDEPLOY_ANNOTATION, render::webhook_secret, secrets};

/// Rate limited: the endpoint is public and every call reads from the cluster.
pub fn router(rate_limiter: &mut RateLimiter) -> ApiRouter {
  ApiRouter::new()
    .api_route("/{name}", post_with(trigger, |op| op.id("triggerWebhook")))
    .layer(rate_limiter.create_limiter())
}

async fn trigger(
  kube: Kube,
  Path(path): Path<AppPath>,
  TypedHeader(Authorization(bearer)): TypedHeader<Authorization<Bearer>>,
) -> Result<StatusCode> {
  // a missing app and a wrong token look the same; invalid names never reach the cluster
  if !valid_name(&path.name) {
    bail!(UNAUTHORIZED, "invalid token");
  }
  let Some(app) = kube.app(&path.name).await? else {
    bail!(UNAUTHORIZED, "invalid token");
  };
  let values = secrets::read(kube.client()?, &app, &webhook_secret(&app)).await?;
  let valid = values
    .get(secrets::WEBHOOK_KEY)
    .is_some_and(|token| secrets::token_matches(token, bearer.token()));
  if !valid {
    bail!(UNAUTHORIZED, "invalid token");
  }
  tracing::info!("Webhook redeploy of App {}", app.name_any());
  annotate(&kube, &path, REDEPLOY_ANNOTATION).await?;
  Ok(StatusCode::ACCEPTED)
}
