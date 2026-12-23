//! Removes images no app needs. An image stays while it runs, while it is one of the last deploys
//! of its app, while it was deployed or first seen recently, and the tags Kuiper puts on the kept
//! ones save them from Zot's garbage collection of untagged images. A repository pushed before
//! its app exists is reserved for the pusher while it has fresh images. Repositories of deleted
//! apps, orphans and nested repositories of older versions go entirely.
use std::{
  collections::{BTreeMap, HashMap, HashSet},
  time::Duration,
};

use centaurus::{db::init::Connection, error::Result};
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use kube::ResourceExt;
use tracing::{info, warn};

use entity::registry_repository;

use super::{PROTECT_PREFIX, Registry, repository, valid_repository};
use crate::{
  apps::Kube,
  db::DBTrait,
  k8s::{self, crd::App},
};

const INTERVAL: Duration = Duration::from_secs(60 * 60);

/// What the cleanup keeps.
#[derive(Clone, Copy)]
pub struct Keep {
  /// The last deploys of each repository.
  pub deploys: usize,
  /// Images deployed or first seen within this many days.
  pub days: i64,
}

/// The tag that keeps an image of `digest`.
pub fn protect_tag(digest: &str) -> String {
  format!("{PROTECT_PREFIX}{}", digest.replace(':', "-"))
}

/// Digests of `repo` the app still needs.
pub fn kept(
  app: &App,
  repo: &str,
  host: &str,
  first_seen: &HashMap<String, DateTime<FixedOffset>>,
  now: DateTime<Utc>,
  keep: Keep,
) -> HashSet<String> {
  let since = now - TimeDelta::days(keep.days);
  let mut kept = HashSet::new();
  let status = app.status.clone().unwrap_or_default();
  if repository(&app.spec.image, host).as_deref() == Some(repo)
    && let Some(digest) = status.digest
  {
    kept.insert(digest);
  }
  let deploys = status
    .history
    .iter()
    .filter(|d| repository(&d.image, host).as_deref() == Some(repo))
    .filter_map(|d| d.digest.clone().map(|digest| (digest, d.at.clone())));
  for (i, (digest, at)) in deploys.enumerate() {
    let recent = DateTime::parse_from_rfc3339(&at).is_ok_and(|at| at >= since);
    if i < keep.deploys || recent {
      kept.insert(digest);
    }
  }
  kept.extend(fresh(first_seen, now, keep));
  kept
}

/// Digests first seen within the kept days, the grace time of fresh pushes.
pub fn fresh(
  first_seen: &HashMap<String, DateTime<FixedOffset>>,
  now: DateTime<Utc>,
  keep: Keep,
) -> HashSet<String> {
  let since = now - TimeDelta::days(keep.days);
  first_seen
    .iter()
    .filter(|(_, seen)| **seen >= since)
    .map(|(digest, _)| digest.clone())
    .collect()
}

/// A reservation ends with its last image, or after the kept days if nothing was pushed.
pub fn reservation_ends(
  created_at: DateTime<FixedOffset>,
  had_images: bool,
  kept_any: bool,
  now: DateTime<Utc>,
  keep: Keep,
) -> bool {
  !kept_any && (had_images || created_at < now - TimeDelta::days(keep.days))
}

/// Runs the cleanup every hour and when triggered.
pub fn spawn(registry: Registry, db: Connection, kube: Kube) {
  tokio::spawn(async move {
    loop {
      if let Err(e) = run(&registry, &db, &kube).await {
        warn!("Registry cleanup failed: {}", e.error);
      }
      tokio::select! {
        _ = tokio::time::sleep(INTERVAL) => {}
        _ = registry.0.cleanup.notified() => {}
      }
    }
  });
}

/// The images of a repository by digest, with their tags.
pub async fn images(registry: &Registry, repo: &str) -> Result<BTreeMap<String, Vec<String>>> {
  let mut images: BTreeMap<String, Vec<String>> = BTreeMap::new();
  for tag in registry.zot().tags(registry, repo).await? {
    if let Some(manifest) = registry.zot().manifest(registry, repo, &tag).await? {
      images.entry(manifest.digest).or_default().push(tag);
    }
  }
  Ok(images)
}

pub async fn run(registry: &Registry, db: &Connection, kube: &Kube) -> Result<()> {
  let apps = k8s::cached(&kube.stores()?.apps).await?;
  let now = Utc::now();
  for repo in db.registry().repositories().await? {
    // one broken repository does not keep the others from being cleaned up
    if let Err(e) = clean(registry, db, &apps, &repo, now).await {
      warn!("Cleanup of repository {} failed: {}", repo.name, e.error);
    }
  }
  Ok(())
}

async fn clean(
  registry: &Registry,
  db: &Connection,
  apps: &[std::sync::Arc<App>],
  repository: &registry_repository::Model,
  now: DateTime<Utc>,
) -> Result<()> {
  let repo = repository.name.as_str();
  let images = images(registry, repo).await?;
  // an app that is being deleted is gone for its images
  let app = apps
    .iter()
    .find(|a| a.name_any() == repo && a.metadata.deletion_timestamp.is_none());
  let reserved = app.is_none() && repository.owner.is_some() && valid_repository(repo);
  if app.is_none() && !reserved {
    for digest in images.keys() {
      registry.zot().delete(registry, repo, digest).await?;
    }
    db.registry().remove_repository(repo).await?;
    info!("Removed repository {repo} without app");
    return Ok(());
  }
  let digests: Vec<String> = images.keys().cloned().collect();
  let seen = db.registry().seen(repo, &digests).await?;
  let kept = match app {
    Some(app) => kept(app, repo, registry.host(), &seen, now, registry.keep()),
    None => fresh(&seen, now, registry.keep()),
  };
  for (digest, tags) in &images {
    if kept.contains(digest) {
      if !tags.contains(&protect_tag(digest)) {
        protect(registry, repo, digest).await?;
      }
    } else {
      info!("Removing unused image {repo}@{digest}");
      registry.zot().delete(registry, repo, digest).await?;
      db.registry().remove_image(repo, digest).await?;
    }
  }
  if reserved
    && reservation_ends(
      repository.created_at,
      !images.is_empty(),
      !kept.is_empty(),
      now,
      registry.keep(),
    )
  {
    db.registry().remove_repository(repo).await?;
    info!("Reservation of {repo} ended");
  }
  Ok(())
}

/// Tags the image, so Zot keeps it once its other tags move on.
pub async fn protect(registry: &Registry, repo: &str, digest: &str) -> Result<()> {
  if let Some(manifest) = registry.zot().manifest(registry, repo, digest).await? {
    registry
      .zot()
      .tag(registry, repo, &protect_tag(digest), &manifest)
      .await?;
  }
  Ok(())
}

#[cfg(test)]
mod test {
  use serde_json::json;

  use super::*;

  const HOST: &str = "r.io";

  fn app(image: &str, digest: Option<&str>, history: Vec<(&str, &str, &str)>) -> App {
    serde_json::from_value(json!({
      "apiVersion": "kuiper.profidev.io/v1alpha1",
      "kind": "App",
      "metadata": { "name": "web" },
      "spec": { "image": image },
      "status": {
        "digest": digest,
        "history": history.iter().map(|(image, digest, at)| json!({
          "image": image, "digest": digest, "at": at, "reason": "Redeploy"
        })).collect::<Vec<_>>()
      }
    }))
    .unwrap()
  }

  fn keep() -> Keep {
    Keep {
      deploys: 2,
      days: 3,
    }
  }

  fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-12-23T12:00:00Z")
      .unwrap()
      .to_utc()
  }

  #[test]
  fn keeps_current_last_deploys_and_recent() {
    let app = app(
      "r.io/web:1",
      Some("d1"),
      vec![
        ("r.io/web:1", "d1", "2026-12-01T00:00:00Z"),
        ("r.io/web:1", "d2", "2026-11-01T00:00:00Z"),
        ("r.io/web:1", "d3", "2026-10-01T00:00:00Z"),
        ("r.io/web/api:1", "d4", "2026-09-01T00:00:00Z"),
        ("r.io/web:1", "d5", "2026-09-01T00:00:00Z"),
      ],
    );
    let kept = kept(&app, "web", HOST, &HashMap::new(), now(), keep());
    assert_eq!(kept, HashSet::from(["d1".into(), "d2".into()]));
  }

  #[test]
  fn deploys_count_only_images_of_the_registry() {
    let app = app(
      "r.io/web:2",
      Some("b1"),
      vec![
        ("r.io/web:2", "b1", "2026-12-01T00:00:00Z"),
        ("ghcr.io/web:1", "g1", "2026-11-01T00:00:00Z"),
        ("r.io/web:1", "b2", "2026-10-01T00:00:00Z"),
        ("r.io/web:1", "b3", "2026-09-01T00:00:00Z"),
      ],
    );
    let kept = kept(&app, "web", HOST, &HashMap::new(), now(), keep());
    assert_eq!(kept, HashSet::from(["b1".into(), "b2".into()]));
  }

  #[test]
  fn keeps_recent_deploys_and_fresh_pushes() {
    let app = app(
      "r.io/web:1",
      Some("d1"),
      vec![
        ("r.io/web:1", "d1", "2026-12-23T00:00:00Z"),
        ("r.io/web:1", "d2", "2026-12-22T00:00:00Z"),
        ("r.io/web:1", "d3", "2026-12-21T00:00:00Z"),
        ("r.io/web:1", "d4", "2026-12-01T00:00:00Z"),
      ],
    );
    let seen = HashMap::from([
      (
        "fresh".to_string(),
        now().fixed_offset() - TimeDelta::hours(5),
      ),
      (
        "old".to_string(),
        now().fixed_offset() - TimeDelta::days(10),
      ),
    ]);
    let kept = kept(&app, "web", HOST, &seen, now(), keep());
    assert_eq!(
      kept,
      HashSet::from(["d1".into(), "d2".into(), "d3".into(), "fresh".into()])
    );
  }

  #[test]
  fn images_of_other_registries_are_not_kept() {
    let app = app(
      "ghcr.io/web:1",
      Some("d1"),
      vec![("ghcr.io/web:1", "d1", "2026-12-23T00:00:00Z")],
    );
    assert!(kept(&app, "web", HOST, &HashMap::new(), now(), keep()).is_empty());
  }

  #[test]
  fn reservations_keep_only_fresh_pushes() {
    let seen = HashMap::from([
      ("new".to_string(), now().fixed_offset() - TimeDelta::days(1)),
      ("old".to_string(), now().fixed_offset() - TimeDelta::days(4)),
    ]);
    assert_eq!(fresh(&seen, now(), keep()), HashSet::from(["new".into()]));
  }

  #[test]
  fn reservations_end_with_their_last_image() {
    let fresh_row = now().fixed_offset() - TimeDelta::days(1);
    let old_row = now().fixed_offset() - TimeDelta::days(4);
    // images left: the name stays reserved
    assert!(!reservation_ends(old_row, true, true, now(), keep()));
    // the last image was removed
    assert!(reservation_ends(fresh_row, true, false, now(), keep()));
    // nothing pushed yet, the push may still run
    assert!(!reservation_ends(fresh_row, false, false, now(), keep()));
    // nothing pushed for the kept days
    assert!(reservation_ends(old_row, false, false, now(), keep()));
  }

  #[test]
  fn protect_tags_are_valid_tags() {
    let tag = protect_tag("sha256:abc");
    assert_eq!(tag, "kuiper-sha256-abc");
  }
}
