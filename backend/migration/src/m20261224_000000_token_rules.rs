//! Access tokens limited to some apps: a restricted token may only do what its rules allow, on
//! top of what its user may do. Apps live in the cluster; the `app` table mirrors their names so
//! rules can reference them and go with their app.
use sea_orm_migration::{prelude::*, schema::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
  async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
    manager
      .alter_table(
        Table::alter()
          .table(AccessToken::Table)
          .add_column(boolean(AccessToken::Restricted).default(false))
          .to_owned(),
      )
      .await?;

    manager
      .create_table(
        Table::create()
          .table(App::Table)
          .if_not_exists()
          .col(string(App::Name).primary_key())
          .col(timestamp_with_time_zone(App::CreatedAt))
          .to_owned(),
      )
      .await?;

    manager
      .create_table(
        Table::create()
          .table(AccessTokenAppRule::Table)
          .if_not_exists()
          .col(pk_uuid(AccessTokenAppRule::Id))
          .col(uuid(AccessTokenAppRule::TokenId))
          .col(string(AccessTokenAppRule::App))
          .col(boolean(AccessTokenAppRule::Pull))
          .col(boolean(AccessTokenAppRule::Push))
          .col(boolean(AccessTokenAppRule::Delete))
          .col(boolean(AccessTokenAppRule::Redeploy))
          .foreign_key(
            ForeignKey::create()
              .from(AccessTokenAppRule::Table, AccessTokenAppRule::TokenId)
              .to(AccessToken::Table, AccessToken::Id)
              .on_delete(ForeignKeyAction::Cascade)
              .on_update(ForeignKeyAction::Cascade),
          )
          .foreign_key(
            ForeignKey::create()
              .from(AccessTokenAppRule::Table, AccessTokenAppRule::App)
              .to(App::Table, App::Name)
              .on_delete(ForeignKeyAction::Cascade)
              .on_update(ForeignKeyAction::Cascade),
          )
          .to_owned(),
      )
      .await?;

    manager
      .create_index(
        Index::create()
          .name("idx_access_token_app_rule_token_app")
          .table(AccessTokenAppRule::Table)
          .col(AccessTokenAppRule::TokenId)
          .col(AccessTokenAppRule::App)
          .unique()
          .to_owned(),
      )
      .await
  }

  async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
    manager
      .drop_table(Table::drop().table(AccessTokenAppRule::Table).to_owned())
      .await?;
    manager
      .drop_table(Table::drop().table(App::Table).to_owned())
      .await?;
    manager
      .alter_table(
        Table::alter()
          .table(AccessToken::Table)
          .drop_column(AccessToken::Restricted)
          .to_owned(),
      )
      .await
  }
}

#[derive(DeriveIden)]
enum AccessToken {
  Table,
  Id,
  Restricted,
}

#[derive(DeriveIden)]
enum App {
  Table,
  Name,
  CreatedAt,
}

#[derive(DeriveIden)]
enum AccessTokenAppRule {
  Table,
  Id,
  TokenId,
  App,
  Pull,
  Push,
  Delete,
  Redeploy,
}
