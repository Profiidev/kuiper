//! The images of the apps a user may access, and deleting one.
use aide::axum::{
  ApiRouter,
  routing::{delete_with, get_with},
};
use axum::{Json, extract::Query};
use centaurus::{backend::auth::jwt_auth::JwtAuth, bail, db::init::Connection, error::Result};
use chrono::{DateTime, FixedOffset, Utc};
use kube::ResourceExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{PROTECT_PREFIX, RegistryState, app_of, cleanup, valid_digest, valid_repository};
use crate::{
  apps::{Kube, access::Caller},
  db::DBTrait,
  k8s,
};

pub fn router() -> ApiRouter {
  ApiRouter::new()
    .api_route("/", get_with(list, |op| op.id("listRegistryImages")))
    .api_route("/", delete_with(delete, |op| op.id("deleteRegistryImage")))
}

#[derive(Serialize, JsonSchema)]
struct RepositoryInfo {
  name: String,
  app: String,
  images: Vec<ImageInfo>,
}

#[derive(Serialize, JsonSchema)]
struct ImageInfo {
  digest: String,
  /// Tags pushed by users, without the ones Kuiper sets.
  tags: Vec<String>,
  size: u64,
  first_seen: Option<DateTime<FixedOffset>>,
  /// The app runs this image.
  in_use: bool,
  /// The cleanup keeps this image.
  kept: bool,
}

async fn list(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  registry: RegistryState,
) -> Result<Json<Vec<RepositoryInfo>>> {
  let registry = registry.get()?;
  let caller = Caller::load(&db, auth.user_id).await?;
  let apps = k8s::cached(&kube.stores()?.apps).await?;
  let mut repos = db.registry().repositories().await?;
  repos.sort();
  let mut out = Vec::new();
  for repo in repos {
    let Some(app) = apps
      .iter()
      .find(|a| a.name_any() == app_of(&repo) && caller.can_access(&a.spec.access))
    else {
      continue;
    };
    let images = cleanup::images(registry, &repo).await?;
    let digests: Vec<String> = images.keys().cloned().collect();
    let seen = db.registry().seen(&repo, &digests).await?;
    let kept = cleanup::kept(
      app,
      &repo,
      registry.host(),
      &seen,
      Utc::now(),
      registry.keep(),
    );
    let current = app.status.as_ref().and_then(|s| s.digest.clone());
    let runs_repo = registry.repository(&app.spec.image).as_deref() == Some(repo.as_str());
    let mut infos = Vec::new();
    for (digest, tags) in images {
      let size = match registry.zot().manifest(registry, &repo, &digest).await? {
        Some(manifest) => registry.zot().size(registry, &repo, &manifest).await?,
        None => 0,
      };
      infos.push(ImageInfo {
        in_use: runs_repo && current.as_ref() == Some(&digest),
        kept: kept.contains(&digest),
        first_seen: seen.get(&digest).copied(),
        tags: tags
          .into_iter()
          .filter(|t| !t.starts_with(PROTECT_PREFIX))
          .collect(),
        size,
        digest,
      });
    }
    infos.sort_by_key(|i| std::cmp::Reverse(i.first_seen));
    out.push(RepositoryInfo {
      app: app.name_any(),
      name: repo,
      images: infos,
    });
  }
  Ok(Json(out))
}

#[derive(Deserialize, JsonSchema)]
struct ImageQuery {
  repository: String,
  digest: String,
}

async fn delete(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  registry: RegistryState,
  Query(query): Query<ImageQuery>,
) -> Result<()> {
  let registry = registry.get()?;
  let caller = Caller::load(&db, auth.user_id).await?;
  let Some(app) = kube.app(app_of(&query.repository)).await? else {
    bail!(NOT_FOUND, "image not found");
  };
  caller.check(&app)?;
  if !valid_digest(&query.digest) || !valid_repository(&query.repository) {
    bail!(BAD_REQUEST, "invalid image");
  }
  let runs = app.status.as_ref().and_then(|s| s.digest.as_deref()) == Some(query.digest.as_str())
    && registry.repository(&app.spec.image).as_deref() == Some(query.repository.as_str());
  if runs {
    bail!(CONFLICT, "the app runs this image");
  }
  registry
    .zot()
    .delete(registry, &query.repository, &query.digest)
    .await?;
  db.registry()
    .remove_image(&query.repository, &query.digest)
    .await?;
  Ok(())
}
