//! Names of the apps in the cluster, so token rules can reference them.
use centaurus::error::Result;
use chrono::Utc;
use entity::{app, prelude::*};
use sea_orm::{ActiveValue::Set, prelude::*};

pub struct AppTable<'db> {
  db: &'db DatabaseConnection,
}

impl<'db> AppTable<'db> {
  pub fn new(db: &'db DatabaseConnection) -> Self {
    Self { db }
  }

  /// Adds the app if it is not known yet.
  pub async fn ensure(&self, name: &str) -> Result<()> {
    let model = app::ActiveModel {
      name: Set(name.into()),
      created_at: Set(Utc::now().fixed_offset()),
    };
    App::insert(model)
      .on_conflict_do_nothing()
      .exec(self.db)
      .await?;
    Ok(())
  }

  /// Removes the app, its token rules go with it.
  pub async fn delete(&self, name: &str) -> Result<()> {
    App::delete_by_id(name.to_string()).exec(self.db).await?;
    Ok(())
  }

  /// Which of `names` are known apps.
  pub async fn existing(&self, names: &[String]) -> Result<Vec<String>> {
    Ok(
      App::find()
        .filter(app::Column::Name.is_in(names.iter().cloned()))
        .all(self.db)
        .await?
        .into_iter()
        .map(|a| a.name)
        .collect(),
    )
  }
}
