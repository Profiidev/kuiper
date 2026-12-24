//! Redeploy trigger for CI: `POST /api/webhook/{name}` with `Authorization: Bearer <access token>`.
//! An optional JSON body `{ "tag": "..." }` first points an app on the built-in registry at that
//! tag. The operator then resolves the digest of the image and only rolls the pods when it changed.
use aide::axum::{ApiRouter, routing::post_with};
use axum::{Json, extract::Path};
use axum_extra::{
  TypedHeader,
  headers::{Authorization, authorization::Bearer},
};
use centaurus::{
  backend::middleware::rate_limiter::RateLimiter, bail, db::init::Connection, error::Result,
};
use chrono::Utc;
use http::StatusCode;
use kube::{
  Api, ResourceExt,
  api::{Patch, PatchParams},
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use super::{AppPath, Kube, kube_error, valid_name};
use crate::{
  k8s::{REDEPLOY_ANNOTATION, crd::App},
  registry::{RegistryState, token::authenticate},
};

/// Rate limited: the endpoint is public and every call reads from the cluster.
pub fn router(rate_limiter: &mut RateLimiter) -> ApiRouter {
  ApiRouter::new()
    .api_route("/{name}", post_with(trigger, |op| op.id("triggerWebhook")))
    .layer(rate_limiter.create_limiter())
}

#[derive(Deserialize, JsonSchema)]
struct WebhookReq {
  /// Deploys this tag of the app's image on the built-in registry.
  tag: Option<String>,
}

/// A tag as the distribution spec allows it.
pub fn valid_tag(tag: &str) -> bool {
  let mut chars = tag.chars();
  tag.len() <= 128
    && chars
      .next()
      .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

async fn trigger(
  kube: Kube,
  db: Connection,
  registry: RegistryState,
  Path(path): Path<AppPath>,
  TypedHeader(Authorization(bearer)): TypedHeader<Authorization<Bearer>>,
  body: Option<Json<WebhookReq>>,
) -> Result<StatusCode> {
  let Some((caller, rules)) = authenticate(&db, bearer.token()).await? else {
    bail!(UNAUTHORIZED, "invalid token");
  };
  // a missing app and one the token may not redeploy look the same; invalid names never reach
  // the cluster
  if !valid_name(&path.name) || !rules.allows(&path.name, "redeploy") {
    bail!(NOT_FOUND, "app not found");
  }
  let Some(app) = kube.app(&path.name).await? else {
    bail!(NOT_FOUND, "app not found");
  };
  caller.check(&app)?;

  let mut patch =
    json!({ "metadata": { "annotations": { REDEPLOY_ANNOTATION: Utc::now().to_rfc3339() } } });
  if let Some(tag) = body.and_then(|Json(b)| b.tag) {
    if !valid_tag(&tag) {
      bail!(BAD_REQUEST, "invalid tag");
    }
    let Some(registry) = registry.0.as_ref() else {
      bail!(BAD_REQUEST, "a tag needs the built-in registry");
    };
    if registry.repository(&app.spec.image).as_deref() != Some(path.name.as_str()) {
      bail!(
        BAD_REQUEST,
        format!(
          "a tag needs the app image {}/{}",
          registry.host(),
          path.name
        )
      );
    }
    patch["spec"] = json!({ "image": format!("{}/{}:{tag}", registry.host(), path.name) });
  }

  tracing::info!("Webhook redeploy of App {}", app.name_any());
  let api: Api<App> = kube.api()?;
  api
    .patch(&path.name, &PatchParams::default(), &Patch::Merge(patch))
    .await
    .map_err(kube_error)?;
  Ok(StatusCode::ACCEPTED)
}

#[cfg(test)]
mod test {
  use super::valid_tag;

  #[test]
  fn tags_follow_the_distribution_spec() {
    for tag in ["latest", "v1.2.3", "_x", "a-b_c.d", &"a".repeat(128)] {
      assert!(valid_tag(tag), "{tag}");
    }
    for tag in ["", ".a", "-a", "a/b", "a:b", "a b", &"a".repeat(129)] {
      assert!(!valid_tag(tag), "{tag}");
    }
  }
}
