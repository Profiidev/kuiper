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

  pub async fn repositories(&self) -> Result<Vec<registry_repository::Model>> {
    Ok(RegistryRepository::find().all(self.db).await?)
  }

  pub async fn repository(&self, name: &str) -> Result<Option<registry_repository::Model>> {
    Ok(
      RegistryRepository::find_by_id(name.to_string())
        .one(self.db)
        .await?,
    )
  }

  /// Remembers a repository a push was allowed to, it may not exist in the registry yet.
  pub async fn add_repository(&self, name: &str) -> Result<()> {
    let model = registry_repository::ActiveModel {
      name: Set(name.into()),
      created_at: Set(Utc::now().fixed_offset()),
      owner: Set(None),
    };
    RegistryRepository::insert(model)
      .on_conflict_do_nothing()
      .exec(self.db)
      .await?;
    Ok(())
  }

  /// Reserves the repository of an app that does not exist yet for `user`, unless someone else
  /// holds it. Returns whether `user` holds it now.
  pub async fn reserve(&self, name: &str, user: Uuid) -> Result<bool> {
    let model = registry_repository::ActiveModel {
      name: Set(name.into()),
      created_at: Set(Utc::now().fixed_offset()),
      owner: Set(Some(user)),
    };
    RegistryRepository::insert(model)
      .on_conflict_do_nothing()
      .exec(self.db)
      .await?;
    // a repository left by a deleted app or user has no owner, the first push takes it
    RegistryRepository::update_many()
      .col_expr(registry_repository::Column::Owner, Expr::value(user))
      .filter(registry_repository::Column::Name.eq(name))
      .filter(registry_repository::Column::Owner.is_null())
      .exec(self.db)
      .await?;
    Ok(
      self
        .repository(name)
        .await?
        .is_some_and(|r| r.owner == Some(user)),
    )
  }

  /// How many repositories `user` holds for apps that do not exist yet.
  pub async fn count_reserved(&self, user: Uuid) -> Result<u64> {
    Ok(
      RegistryRepository::find()
        .filter(registry_repository::Column::Owner.eq(user))
        .count(self.db)
        .await?,
    )
  }

  /// Hands a reserved repository over to its new app.
  pub async fn clear_owner(&self, name: &str) -> Result<()> {
    RegistryRepository::update_many()
      .col_expr(
        registry_repository::Column::Owner,
        Expr::value(Option::<Uuid>::None),
      )
      .filter(registry_repository::Column::Name.eq(name))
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
