//! Tables of the built-in registry: personal access tokens, the repositories pushed to it and the
//! time Kuiper first saw each image, which protects fresh pushes from the cleanup. A repository
//! without app is reserved for the user who pushed it.
use centaurus::db::migrations::m3_user::User;
use sea_orm_migration::{prelude::*, schema::*};

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
  async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
    manager
      .create_table(
        Table::create()
          .table(AccessToken::Table)
          .if_not_exists()
          .col(pk_uuid(AccessToken::Id))
          .col(uuid(AccessToken::UserId))
          .col(string(AccessToken::Name))
          .col(string_uniq(AccessToken::TokenHash))
          .col(timestamp_with_time_zone(AccessToken::CreatedAt))
          .col(timestamp_with_time_zone_null(AccessToken::ExpiresAt))
          .col(timestamp_with_time_zone_null(AccessToken::LastUsedAt))
          .foreign_key(
            ForeignKey::create()
              .from(AccessToken::Table, AccessToken::UserId)
              .to(User::Table, User::Id)
              .on_delete(ForeignKeyAction::Cascade)
              .on_update(ForeignKeyAction::Cascade),
          )
          .to_owned(),
      )
      .await?;

    manager
      .create_table(
        Table::create()
          .table(RegistryRepository::Table)
          .if_not_exists()
          .col(string(RegistryRepository::Name).primary_key())
          .col(timestamp_with_time_zone(RegistryRepository::CreatedAt))
          .col(uuid_null(RegistryRepository::Owner))
          // without its owner the repository is an orphan, the cleanup deletes its images
          .foreign_key(
            ForeignKey::create()
              .from(RegistryRepository::Table, RegistryRepository::Owner)
              .to(User::Table, User::Id)
              .on_delete(ForeignKeyAction::SetNull)
              .on_update(ForeignKeyAction::Cascade),
          )
          .to_owned(),
      )
      .await?;

    manager
      .create_table(
        Table::create()
          .table(RegistryImage::Table)
          .if_not_exists()
          .col(string(RegistryImage::Repo))
          .col(string(RegistryImage::Digest))
          .col(timestamp_with_time_zone(RegistryImage::FirstSeen))
          .primary_key(
            Index::create()
              .col(RegistryImage::Repo)
              .col(RegistryImage::Digest),
          )
          .foreign_key(
            ForeignKey::create()
              .from(RegistryImage::Table, RegistryImage::Repo)
              .to(RegistryRepository::Table, RegistryRepository::Name)
              .on_delete(ForeignKeyAction::Cascade)
              .on_update(ForeignKeyAction::Cascade),
          )
          .to_owned(),
      )
      .await
  }

  async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
    manager
      .drop_table(Table::drop().table(RegistryImage::Table).to_owned())
      .await?;
    manager
      .drop_table(Table::drop().table(RegistryRepository::Table).to_owned())
      .await?;
    manager
      .drop_table(Table::drop().table(AccessToken::Table).to_owned())
      .await
  }
}

#[derive(DeriveIden)]
enum AccessToken {
  Table,
  Id,
  UserId,
  Name,
  TokenHash,
  CreatedAt,
  ExpiresAt,
  LastUsedAt,
}

#[derive(DeriveIden)]
enum RegistryRepository {
  Table,
  Name,
  CreatedAt,
  Owner,
}

#[derive(DeriveIden)]
enum RegistryImage {
  Table,
  Repo,
  Digest,
  FirstSeen,
}
