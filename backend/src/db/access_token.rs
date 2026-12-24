use centaurus::error::Result;
use chrono::{DateTime, FixedOffset, Utc};
use entity::{access_token, access_token_app_rule, prelude::*};
use schemars::JsonSchema;
use sea_orm::{ActiveValue::Set, TransactionTrait, prelude::*};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// `last_used_at` is written at most this often.
const LAST_USED_INTERVAL: chrono::TimeDelta = chrono::TimeDelta::minutes(5);

/// What a restricted token may do with the app or registry name `app`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AppRule {
  pub app: String,
  pub pull: bool,
  pub push: bool,
  pub delete: bool,
  pub redeploy: bool,
}

impl From<access_token_app_rule::Model> for AppRule {
  fn from(r: access_token_app_rule::Model) -> Self {
    Self {
      app: r.app,
      pull: r.pull,
      push: r.push,
      delete: r.delete,
      redeploy: r.redeploy,
    }
  }
}

pub struct AccessTokenTable<'db> {
  db: &'db DatabaseConnection,
}

impl<'db> AccessTokenTable<'db> {
  pub fn new(db: &'db DatabaseConnection) -> Self {
    Self { db }
  }

  /// The tokens of the user with their rules.
  pub async fn list(&self, user: Uuid) -> Result<Vec<(access_token::Model, Vec<AppRule>)>> {
    Ok(
      AccessToken::find()
        .filter(access_token::Column::UserId.eq(user))
        .find_with_related(AccessTokenAppRule)
        .all(self.db)
        .await?
        .into_iter()
        .map(|(token, rules)| (token, rules.into_iter().map(Into::into).collect()))
        .collect(),
    )
  }

  /// The rules of a token, empty for an unrestricted one.
  pub async fn rules(&self, token: Uuid) -> Result<Vec<AppRule>> {
    Ok(
      AccessTokenAppRule::find()
        .filter(access_token_app_rule::Column::TokenId.eq(token))
        .all(self.db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect(),
    )
  }

  /// `rules` restricts the token to these apps, `None` leaves it unrestricted.
  pub async fn create(
    &self,
    user: Uuid,
    name: String,
    token_hash: String,
    expires_at: Option<DateTime<FixedOffset>>,
    rules: Option<&[AppRule]>,
  ) -> Result<access_token::Model> {
    let txn = self.db.begin().await?;
    let model = access_token::ActiveModel {
      id: Set(Uuid::new_v4()),
      user_id: Set(user),
      name: Set(name),
      token_hash: Set(token_hash),
      created_at: Set(Utc::now().fixed_offset()),
      expires_at: Set(expires_at),
      last_used_at: Set(None),
      restricted: Set(rules.is_some()),
    }
    .insert(&txn)
    .await?;
    insert_rules(&txn, model.id, rules.unwrap_or_default()).await?;
    txn.commit().await?;
    Ok(model)
  }

  /// A token of the user with its rules.
  pub async fn get(
    &self,
    user: Uuid,
    id: Uuid,
  ) -> Result<Option<(access_token::Model, Vec<AppRule>)>> {
    let Some(token) = AccessToken::find_by_id(id)
      .filter(access_token::Column::UserId.eq(user))
      .one(self.db)
      .await?
    else {
      return Ok(None);
    };
    let rules = self.rules(id).await?;
    Ok(Some((token, rules)))
  }

  /// Replaces name, expiry and restriction of a token of the user, `None` if the user has no token
  /// with this id.
  pub async fn update(
    &self,
    user: Uuid,
    id: Uuid,
    name: String,
    expires_at: Option<DateTime<FixedOffset>>,
    rules: Option<&[AppRule]>,
  ) -> Result<Option<access_token::Model>> {
    let txn = self.db.begin().await?;
    let Some(token) = AccessToken::find_by_id(id)
      .filter(access_token::Column::UserId.eq(user))
      .one(&txn)
      .await?
    else {
      return Ok(None);
    };
    let mut active: access_token::ActiveModel = token.into();
    active.name = Set(name);
    active.expires_at = Set(expires_at);
    active.restricted = Set(rules.is_some());
    let token = active.update(&txn).await?;
    AccessTokenAppRule::delete_many()
      .filter(access_token_app_rule::Column::TokenId.eq(id))
      .exec(&txn)
      .await?;
    insert_rules(&txn, id, rules.unwrap_or_default()).await?;
    txn.commit().await?;
    Ok(Some(token))
  }

  /// Gives a token of the user a new secret, `None` if the user has no token with this id.
  pub async fn set_hash(
    &self,
    user: Uuid,
    id: Uuid,
    token_hash: String,
  ) -> Result<Option<access_token::Model>> {
    let Some(token) = AccessToken::find_by_id(id)
      .filter(access_token::Column::UserId.eq(user))
      .one(self.db)
      .await?
    else {
      return Ok(None);
    };
    let mut active: access_token::ActiveModel = token.into();
    active.token_hash = Set(token_hash);
    Ok(Some(active.update(self.db).await?))
  }

  /// Deletes the expired tokens of the user, returns how many.
  pub async fn delete_expired(&self, user: Uuid) -> Result<u64> {
    let res = AccessToken::delete_many()
      .filter(access_token::Column::UserId.eq(user))
      .filter(access_token::Column::ExpiresAt.lte(Utc::now().fixed_offset()))
      .exec(self.db)
      .await?;
    Ok(res.rows_affected)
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

async fn insert_rules(db: &impl ConnectionTrait, token: Uuid, rules: &[AppRule]) -> Result<()> {
  if rules.is_empty() {
    return Ok(());
  }
  let models = rules.iter().map(|r| access_token_app_rule::ActiveModel {
    id: Set(Uuid::new_v4()),
    token_id: Set(token),
    app: Set(r.app.clone()),
    pull: Set(r.pull),
    push: Set(r.push),
    delete: Set(r.delete),
    redeploy: Set(r.redeploy),
  });
  AccessTokenAppRule::insert_many(models).exec(db).await?;
  Ok(())
}
