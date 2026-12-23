//! The images of the apps a user may access and of the names they reserved, deleting one, and
//! releasing a reservation.
use aide::axum::{
  ApiRouter,
  routing::{delete_with, get_with},
};
use axum::{Json, extract::Query};
use centaurus::{
  backend::auth::jwt_auth::JwtAuth,
  bail,
  db::{init::Connection, tables::ConnectionExt},
  error::Result,
};
use chrono::{DateTime, FixedOffset, Utc};
use kube::ResourceExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use entity::registry_repository;
use uuid::Uuid;

use super::{PROTECT_PREFIX, Registry, RegistryState, cleanup, valid_digest, valid_repository};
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

pub fn reservations_router() -> ApiRouter {
  ApiRouter::new().api_route("/", delete_with(release, |op| op.id("releaseReservation")))
}

#[derive(Serialize, JsonSchema)]
struct RepositoryInfo {
  /// Name of the repository and of its app.
  name: String,
  /// No app has this name yet, the repository is reserved for the user who pushed it.
  reservation: Option<ReservationInfo>,
  images: Vec<ImageInfo>,
}

#[derive(Serialize, JsonSchema)]
struct ReservationInfo {
  owner: Uuid,
  owner_name: String,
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

/// The images of a repository, of `app` or of a reservation, newest first.
async fn images(
  registry: &Registry,
  db: &Connection,
  app: Option<&k8s::crd::App>,
  repo: &registry_repository::Model,
) -> Result<Vec<ImageInfo>> {
  let name = repo.name.as_str();
  let images = cleanup::images(registry, name).await?;
  let digests: Vec<String> = images.keys().cloned().collect();
  let seen = db.registry().seen(name, &digests).await?;
  let now = Utc::now();
  let kept = match app {
    Some(app) => cleanup::kept(app, name, registry.host(), &seen, now, registry.keep()),
    None => cleanup::fresh(&seen, now, registry.keep()),
  };
  let current = app
    .filter(|a| registry.repository(&a.spec.image).as_deref() == Some(name))
    .and_then(|a| a.status.as_ref())
    .and_then(|s| s.digest.clone());
  let mut infos = Vec::new();
  for (digest, tags) in images {
    let size = match registry.zot().manifest(registry, name, &digest).await? {
      Some(manifest) => registry.zot().size(registry, name, &manifest).await?,
      None => 0,
    };
    infos.push(ImageInfo {
      in_use: current.as_ref() == Some(&digest),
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
  Ok(infos)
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
  repos.sort_by(|a, b| a.name.cmp(&b.name));
  let mut out = Vec::new();
  for repo in repos {
    let app = apps.iter().find(|a| a.name_any() == repo.name);
    let reservation = match (app, repo.owner) {
      (Some(app), _) if caller.can_access(&app.spec.access) => None,
      (None, Some(owner)) if owner == caller.user || caller.admin => Some(ReservationInfo {
        owner,
        owner_name: db.user().get_user_by_id(owner).await?.name,
      }),
      _ => continue,
    };
    let images = images(registry, &db, app.map(|a| a.as_ref()), &repo).await?;
    out.push(RepositoryInfo {
      name: repo.name,
      reservation,
      images,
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
  if !valid_digest(&query.digest) || !valid_repository(&query.repository) {
    bail!(BAD_REQUEST, "invalid image");
  }
  match kube.app(&query.repository).await? {
    Some(app) => {
      caller.check(&app)?;
      let runs = app.status.as_ref().and_then(|s| s.digest.as_deref())
        == Some(query.digest.as_str())
        && registry.repository(&app.spec.image).as_deref() == Some(query.repository.as_str());
      if runs {
        bail!(CONFLICT, "the app runs this image");
      }
    }
    None => {
      reservation_of(&db, &caller, &query.repository).await?;
    }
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

/// The reservation of `name` if the caller holds it or is an admin.
async fn reservation_of(db: &Connection, caller: &Caller, name: &str) -> Result<()> {
  let repo = db.registry().repository(name).await?;
  if !repo.is_some_and(|r| r.owner.is_some_and(|o| o == caller.user || caller.admin)) {
    bail!(NOT_FOUND, "reservation not found");
  }
  Ok(())
}

#[derive(Deserialize, JsonSchema)]
struct ReservationQuery {
  name: String,
}

/// Deletes the images of a reservation and frees its name.
async fn release(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  registry: RegistryState,
  Query(query): Query<ReservationQuery>,
) -> Result<()> {
  let registry = registry.get()?;
  let caller = Caller::load(&db, auth.user_id).await?;
  if !valid_repository(&query.name) || kube.app(&query.name).await?.is_some() {
    bail!(NOT_FOUND, "reservation not found");
  }
  reservation_of(&db, &caller, &query.name).await?;
  for digest in cleanup::images(registry, &query.name).await?.keys() {
    registry.zot().delete(registry, &query.name, digest).await?;
  }
  db.registry().remove_repository(&query.name).await?;
  Ok(())
}
