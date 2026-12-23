use centaurus::error::Result;
use chrono::{DateTime, FixedOffset, Utc};
use entity::{access_token, prelude::*};
use sea_orm::{ActiveValue::Set, prelude::*};
use uuid::Uuid;

/// `last_used_at` is written at most this often.
const LAST_USED_INTERVAL: chrono::TimeDelta = chrono::TimeDelta::minutes(5);

pub struct AccessTokenTable<'db> {
  db: &'db DatabaseConnection,
}

impl<'db> AccessTokenTable<'db> {
  pub fn new(db: &'db DatabaseConnection) -> Self {
    Self { db }
  }

  pub async fn list(&self, user: Uuid) -> Result<Vec<access_token::Model>> {
    Ok(
      AccessToken::find()
        .filter(access_token::Column::UserId.eq(user))
        .all(self.db)
        .await?,
    )
  }

  pub async fn create(
    &self,
    user: Uuid,
    name: String,
    token_hash: String,
    expires_at: Option<DateTime<FixedOffset>>,
  ) -> Result<access_token::Model> {
    let model = access_token::ActiveModel {
      id: Set(Uuid::new_v4()),
      user_id: Set(user),
      name: Set(name),
      token_hash: Set(token_hash),
      created_at: Set(Utc::now().fixed_offset()),
      expires_at: Set(expires_at),
      last_used_at: Set(None),
    };
    Ok(model.insert(self.db).await?)
  }

  /// Deletes a token of the user, false if the user has no token with this id.
  pub async fn delete(&self, user: Uuid, id: Uuid) -> Result<bool> {
    let res = AccessToken::delete_many()
      .filter(access_token::Column::Id.eq(id))
      .filter(access_token::Column::UserId.eq(user))
      .exec(self.db)
      .await?;
    Ok(res.rows_affected > 0)
  }

  /// The token with this hash if it has not expired, and marks it used.
  pub async fn use_token(&self, token_hash: &str) -> Result<Option<access_token::Model>> {
    let Some(token) = AccessToken::find()
      .filter(access_token::Column::TokenHash.eq(token_hash))
      .one(self.db)
      .await?
    else {
      return Ok(None);
    };
    let now = Utc::now().fixed_offset();
    if token.expires_at.is_some_and(|exp| exp <= now) {
      return Ok(None);
    }
    // every pull logs in, so the write is skipped while the last one is recent
    if token
      .last_used_at
      .is_none_or(|used| now - used >= LAST_USED_INTERVAL)
    {
      let mut active: access_token::ActiveModel = token.clone().into();
      active.last_used_at = Set(Some(now));
      active.update(self.db).await?;
    }
    Ok(Some(token))
  }
}
