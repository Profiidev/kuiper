//! Redeploy trigger for CI: `POST /api/webhook/{name}` with
//! `Authorization: Bearer <token>`. The operator then resolves the digest of the image and only
//! rolls the pods when it changed.
use aide::axum::{ApiRouter, routing::post_with};
use axum::extract::Path;
use axum_extra::{
  TypedHeader,
  headers::{Authorization, authorization::Bearer},
};
use centaurus::{bail, error::Result};
use http::StatusCode;
use kube::ResourceExt;

use super::{AppPath, Kube, annotate};
use crate::k8s::{REDEPLOY_ANNOTATION, render::webhook_secret, secrets};

pub fn router() -> ApiRouter {
  ApiRouter::new().api_route("/{name}", post_with(trigger, |op| op.id("triggerWebhook")))
}

async fn trigger(
  kube: Kube,
  Path(path): Path<AppPath>,
  TypedHeader(Authorization(bearer)): TypedHeader<Authorization<Bearer>>,
) -> Result<StatusCode> {
  // a missing app and a wrong token look the same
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
