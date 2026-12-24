use centaurus::db::init::Connection;

use access_token::AccessTokenTable;
use app::AppTable;
use registry::RegistryTable;

pub mod access_token;
mod app;
mod registry;

pub trait DBTrait {
  fn access_token(&self) -> AccessTokenTable<'_>;
  fn app(&self) -> AppTable<'_>;
  fn registry(&self) -> RegistryTable<'_>;
}

impl DBTrait for Connection {
  fn access_token(&self) -> AccessTokenTable<'_> {
    AccessTokenTable::new(self)
  }

  fn app(&self) -> AppTable<'_> {
    AppTable::new(self)
  }

  fn registry(&self) -> RegistryTable<'_> {
    RegistryTable::new(self)
  }
}

#[cfg(test)]
pub(crate) mod test {
  use centaurus::db::init::Connection;
  use migration::{Migrator, MigratorTrait};
  use sea_orm::{ConnectionTrait, Database, DatabaseBackend, Statement};
  use testcontainers_modules::{
    postgres::Postgres,
    testcontainers::{ContainerAsync, ImageExt, runners::AsyncRunner},
  };

  /// Starts a throwaway Postgres container (same major version as production)
  /// and runs all migrations on it.
  ///
  /// The container must be kept alive for the duration of the test; dropping it
  /// stops and removes postgres.
  async fn test_pg_db() -> (Connection, ContainerAsync<Postgres>) {
    let container = Postgres::default()
      .with_tag("18-alpine")
      .start()
      .await
      .expect("Failed to start postgres container");
    let url = format!(
      "postgres://postgres:postgres@{}:{}/postgres",
      container.get_host().await.unwrap(),
      container.get_host_port_ipv4(5432).await.unwrap()
    );

    let conn = Database::connect(url)
      .await
      .expect("Failed to connect to postgres");

    Migrator::up(&conn, None)
      .await
      .expect("Failed to run database migrations");

    (Connection(conn), container)
  }

  async fn pg_table_exists(conn: &Connection, name: &str) -> bool {
    conn
      .query_one_raw(Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT 1 FROM information_schema.tables WHERE table_schema = 'public' AND table_name = $1",
        [name.into()],
      ))
      .await
      .unwrap()
      .is_some()
  }

  #[tokio::test]
  async fn pg_migrations_down_then_up() {
    let (conn, _pg) = test_pg_db().await;
    assert!(pg_table_exists(&conn, "user").await);

    // every migration's `down` must work on postgres
    Migrator::down(&conn.0, None).await.unwrap();
    assert!(!pg_table_exists(&conn, "user").await);

    Migrator::up(&conn.0, None).await.unwrap();
    assert!(pg_table_exists(&conn, "user").await);
  }

  #[tokio::test]
  async fn sqlite_deleting_a_user_revokes_tokens_and_frees_reservations() {
    use centaurus::db::{config::DBConfig, init::init_db, tables::ConnectionExt};

    use super::DBTrait;

    // a file, so every pooled connection sees the same database
    let path = std::env::temp_dir().join(format!("kuiper-fk-{}.db", uuid::Uuid::new_v4()));
    let conn = init_db::<Migrator>(
      &DBConfig::default(),
      &format!("sqlite://{}?mode=rwc", path.display()),
    )
    .await;
    let user = conn
      .user()
      .create_user(
        "gone".into(),
        "gone@example.com".into(),
        "hash".into(),
        "salt".into(),
        false,
        None,
      )
      .await
      .unwrap();
    conn
      .access_token()
      .create(user, "ci".into(), "token-hash".into(), None, None)
      .await
      .unwrap();
    assert!(conn.registry().reserve("web", user).await.unwrap());
    assert!(
      conn
        .access_token()
        .use_token("token-hash")
        .await
        .unwrap()
        .is_some()
    );

    conn.user().delete_user(user).await.unwrap();

    assert!(
      conn
        .access_token()
        .use_token("token-hash")
        .await
        .unwrap()
        .is_none()
    );
    assert_eq!(
      conn
        .registry()
        .repository("web")
        .await
        .unwrap()
        .unwrap()
        .owner,
      None
    );
    let _ = std::fs::remove_file(path);
  }

  pub(crate) async fn sqlite_db() -> (Connection, std::path::PathBuf) {
    use centaurus::db::{config::DBConfig, init::init_db};
    let path = std::env::temp_dir().join(format!("kuiper-db-{}.db", uuid::Uuid::new_v4()));
    let conn = init_db::<Migrator>(
      &DBConfig::default(),
      &format!("sqlite://{}?mode=rwc", path.display()),
    )
    .await;
    (conn, path)
  }

  pub(crate) async fn user(conn: &Connection, name: &str) -> uuid::Uuid {
    use centaurus::db::tables::ConnectionExt;
    conn
      .user()
      .create_user(
        name.into(),
        format!("{name}@example.com"),
        "hash".into(),
        "salt".into(),
        false,
        None,
      )
      .await
      .unwrap()
  }

  #[tokio::test]
  async fn count_reserved_counts_only_own_reservations() {
    use super::DBTrait;
    let (conn, path) = sqlite_db().await;
    let (alice, bob) = (user(&conn, "alice").await, user(&conn, "bob").await);
    assert!(conn.registry().reserve("one", alice).await.unwrap());
    assert!(conn.registry().reserve("two", alice).await.unwrap());
    assert!(!conn.registry().reserve("one", bob).await.unwrap());
    assert_eq!(conn.registry().count_reserved(alice).await.unwrap(), 2);
    assert_eq!(conn.registry().count_reserved(bob).await.unwrap(), 0);
    conn.registry().clear_owner("one").await.unwrap();
    assert_eq!(conn.registry().count_reserved(alice).await.unwrap(), 1);
    let _ = std::fs::remove_file(path);
  }

  #[tokio::test]
  async fn use_token_writes_last_used_at_at_most_every_5_minutes() {
    use entity::{access_token, prelude::AccessToken};
    use sea_orm::{ActiveModelTrait, ActiveValue::Set, EntityTrait};

    use super::DBTrait;
    let (conn, path) = sqlite_db().await;
    let owner = user(&conn, "ci").await;
    conn
      .access_token()
      .create(owner, "ci".into(), "hash".into(), None, None)
      .await
      .unwrap();
    let last_used = async || {
      AccessToken::find()
        .one(&conn.0)
        .await
        .unwrap()
        .unwrap()
        .last_used_at
    };

    conn
      .access_token()
      .use_token("hash")
      .await
      .unwrap()
      .unwrap();
    let first = last_used().await.unwrap();
    conn
      .access_token()
      .use_token("hash")
      .await
      .unwrap()
      .unwrap();
    assert_eq!(
      last_used().await,
      Some(first),
      "written again within 5 minutes"
    );

    let old = chrono::Utc::now().fixed_offset() - chrono::TimeDelta::minutes(6);
    let mut active: access_token::ActiveModel = AccessToken::find()
      .one(&conn.0)
      .await
      .unwrap()
      .unwrap()
      .into();
    active.last_used_at = Set(Some(old));
    active.update(&conn.0).await.unwrap();
    conn
      .access_token()
      .use_token("hash")
      .await
      .unwrap()
      .unwrap();
    assert!(
      last_used().await.unwrap() > old,
      "not written after 5 minutes"
    );
    let _ = std::fs::remove_file(path);
  }

  #[tokio::test]
  async fn deleted_apps_take_their_token_rules() {
    use super::{DBTrait, access_token::AppRule};
    let (conn, _path) = sqlite_db().await;
    let alice = user(&conn, "alice").await;
    let rule = |app: &str| AppRule {
      app: app.into(),
      pull: true,
      push: true,
      delete: false,
      redeploy: true,
    };
    // adding a known app again changes nothing
    for app in ["web", "api", "web"] {
      conn.app().ensure(app).await.unwrap();
    }
    assert_eq!(
      conn
        .app()
        .existing(&["web".into(), "gone".into()])
        .await
        .unwrap(),
      vec!["web".to_string()]
    );
    // a rule needs its app
    assert!(
      conn
        .access_token()
        .create(alice, "x".into(), "h0".into(), None, Some(&[rule("gone")]))
        .await
        .is_err()
    );
    conn
      .access_token()
      .create(
        alice,
        "ci".into(),
        "h1".into(),
        None,
        Some(&[rule("web"), rule("api")]),
      )
      .await
      .unwrap();

    conn.app().delete("web").await.unwrap();
    let tokens = conn.access_token().list(alice).await.unwrap();
    let apps: Vec<String> = tokens[0].1.iter().map(|r| r.app.clone()).collect();
    assert_eq!(apps, ["api"]);
  }

  #[tokio::test]
  async fn delete_expired_removes_only_own_expired_tokens() {
    use super::DBTrait;
    let (conn, path) = sqlite_db().await;
    let (alice, bob) = (user(&conn, "alice").await, user(&conn, "bob").await);
    let past = Some(chrono::Utc::now().fixed_offset() - chrono::TimeDelta::minutes(1));
    let future = Some(chrono::Utc::now().fixed_offset() + chrono::TimeDelta::days(1));
    let tokens = conn.access_token();
    tokens
      .create(alice, "old".into(), "a1".into(), past, None)
      .await
      .unwrap();
    tokens
      .create(alice, "new".into(), "a2".into(), future, None)
      .await
      .unwrap();
    tokens
      .create(alice, "never".into(), "a3".into(), None, None)
      .await
      .unwrap();
    tokens
      .create(bob, "old".into(), "b1".into(), past, None)
      .await
      .unwrap();

    assert_eq!(tokens.delete_expired(alice).await.unwrap(), 1);
    let mut left: Vec<String> = tokens
      .list(alice)
      .await
      .unwrap()
      .into_iter()
      .map(|(t, _)| t.name)
      .collect();
    left.sort();
    assert_eq!(left, ["never", "new"]);
    assert_eq!(
      tokens.list(bob).await.unwrap().len(),
      1,
      "other users keep theirs"
    );
    let _ = std::fs::remove_file(path);
  }
}
