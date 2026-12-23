use std::collections::HashMap;

use centaurus::error::Result;
use chrono::{DateTime, FixedOffset, Utc};
use entity::{prelude::*, registry_image, registry_repository};
use sea_orm::{ActiveValue::Set, prelude::*};

pub struct RegistryTable<'db> {
  db: &'db DatabaseConnection,
}

impl<'db> RegistryTable<'db> {
  pub fn new(db: &'db DatabaseConnection) -> Self {
    Self { db }
  }

  pub async fn repositories(&self) -> Result<Vec<String>> {
    Ok(
      RegistryRepository::find()
        .all(self.db)
        .await?
        .into_iter()
        .map(|r| r.name)
        .collect(),
    )
  }

  /// Remembers a repository a push was allowed to, it may not exist in the registry yet.
  pub async fn add_repository(&self, name: &str) -> Result<()> {
    let model = registry_repository::ActiveModel {
      name: Set(name.into()),
      created_at: Set(Utc::now().fixed_offset()),
    };
    RegistryRepository::insert(model)
      .on_conflict_do_nothing()
      .exec(self.db)
      .await?;
    Ok(())
  }

  /// Forgets the repository and its images.
  pub async fn remove_repository(&self, name: &str) -> Result<()> {
    RegistryRepository::delete_by_id(name.to_string())
      .exec(self.db)
      .await?;
    Ok(())
  }

  /// When each image of the repository was first seen. Images not seen before get now.
  pub async fn seen(
    &self,
    repo: &str,
    digests: &[String],
  ) -> Result<HashMap<String, DateTime<FixedOffset>>> {
    let now = Utc::now().fixed_offset();
    let models: Vec<_> = digests
      .iter()
      .map(|digest| registry_image::ActiveModel {
        repo: Set(repo.into()),
        digest: Set(digest.clone()),
        first_seen: Set(now),
      })
      .collect();
    if !models.is_empty() {
      RegistryImage::insert_many(models)
        .on_conflict_do_nothing()
        .exec(self.db)
        .await?;
    }
    Ok(
      RegistryImage::find()
        .filter(registry_image::Column::Repo.eq(repo))
        .all(self.db)
        .await?
        .into_iter()
        .map(|i| (i.digest, i.first_seen))
        .collect(),
    )
  }

  pub async fn remove_image(&self, repo: &str, digest: &str) -> Result<()> {
    RegistryImage::delete_by_id((repo.to_string(), digest.to_string()))
      .exec(self.db)
      .await?;
    Ok(())
  }
}
