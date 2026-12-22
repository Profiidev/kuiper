//! Who may see and edit an app: admins every app, other users the apps that list them or one
//! of their groups.
use centaurus::{
  backend::auth::permission::Permission,
  bail,
  db::{init::Connection, tables::ConnectionExt},
  error::Result,
  permission,
};
use uuid::Uuid;

use crate::k8s::crd::{Access, App};

permission!(AppCreate, "app:create");
permission!(AppAdmin, "app:admin");
permission!(ProviderView, "provider:view");

pub fn permissions() -> [&'static str; 3] {
  [AppCreate::name(), AppAdmin::name(), ProviderView::name()]
}

/// The caller of a request with everything needed for access checks.
pub struct Caller {
  pub user: Uuid,
  pub groups: Vec<Uuid>,
  pub admin: bool,
}

impl Caller {
  pub async fn load(db: &Connection, user: Uuid) -> Result<Self> {
    let groups = db
      .user()
      .get_user_groups(user)
      .await?
      .into_iter()
      .map(|g| g.uuid)
      .collect();
    let admin = db
      .group()
      .user_hash_permissions(user, AppAdmin::name())
      .await?;
    Ok(Self {
      user,
      groups,
      admin,
    })
  }

  pub fn can_access(&self, access: &Access) -> bool {
    self.admin
      || access.users.contains(&self.user)
      || access.groups.iter().any(|g| self.groups.contains(g))
  }

  pub fn check(&self, app: &App) -> Result<()> {
    if !self.can_access(&app.spec.access) {
      // the same answer as for a missing app, so names of other apps do not leak
      bail!(NOT_FOUND, "app not found");
    }
    Ok(())
  }

  /// Members keep their own access when they edit an app, so they can not lock themselves out
  /// by accident.
  pub fn keep_self(&self, access: &mut Access) {
    if !self.can_access(access) {
      access.users.push(self.user);
    }
  }
}

#[cfg(test)]
mod test {
  use super::*;

  fn caller(admin: bool) -> Caller {
    Caller {
      user: Uuid::from_u128(1),
      groups: vec![Uuid::from_u128(10)],
      admin,
    }
  }

  #[test]
  fn access_by_user_group_or_admin() {
    let user = Access {
      users: vec![Uuid::from_u128(1)],
      groups: vec![],
    };
    let group = Access {
      users: vec![],
      groups: vec![Uuid::from_u128(10)],
    };
    let other = Access {
      users: vec![Uuid::from_u128(2)],
      groups: vec![Uuid::from_u128(20)],
    };
    assert!(caller(false).can_access(&user));
    assert!(caller(false).can_access(&group));
    assert!(!caller(false).can_access(&other));
    assert!(!caller(false).can_access(&Access::default()));
    assert!(caller(true).can_access(&other));
    assert!(caller(true).can_access(&Access::default()));
  }

  #[test]
  fn keep_self_adds_caller_once() {
    let mut access = Access::default();
    caller(false).keep_self(&mut access);
    assert_eq!(access.users, vec![Uuid::from_u128(1)]);
    caller(false).keep_self(&mut access);
    assert_eq!(access.users.len(), 1);

    let mut via_group = Access {
      users: vec![],
      groups: vec![Uuid::from_u128(10)],
    };
    caller(false).keep_self(&mut via_group);
    assert!(via_group.users.is_empty());
  }

  #[test]
  fn permission_names() {
    assert_eq!(permissions(), ["app:create", "app:admin", "provider:view"]);
  }
}
