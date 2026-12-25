//! Who may see and edit an app: admins every app, other users the apps that list them or one
//! of their groups.
use std::marker::PhantomData;

use aide::OperationIo;
use axum::{RequestPartsExt, extract::FromRequestParts};
use axum_extra::{
  TypedHeader,
  headers::{Authorization, authorization::Bearer},
};
use centaurus::{
  backend::{
    auth::{
      jwt_auth::JwtAuth,
      permission::{NoPerm, Permission},
    },
    request::extract::StateExtractExt,
  },
  bail,
  db::{init::Connection, tables::ConnectionExt},
  error::{ErrorReport, Result},
  permission,
};
use http::request::Parts;
use uuid::Uuid;

use crate::{
  k8s::crd::{Access, App},
  registry::token::{TOKEN_PREFIX, TokenRules, authenticate},
};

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

/// A web session or an access token in the `Authorization: Bearer` header.
#[derive(OperationIo)]
pub struct UserAuth<P: Permission = NoPerm> {
  pub user_id: Uuid,
  /// Always unrestricted for web sessions.
  pub rules: TokenRules,
  _perm: PhantomData<P>,
}

impl<P: Permission> UserAuth<P> {
  /// Whether the rules of the token name `app`, a restricted token sees nothing else.
  pub fn sees(&self, app: &str) -> bool {
    ["pull", "push", "delete", "redeploy"]
      .iter()
      .any(|a| self.rules.allows(app, a))
  }
}

impl<S: Sync, P: Permission> FromRequestParts<S> for UserAuth<P> {
  type Rejection = ErrorReport;

  async fn from_request_parts(
    parts: &mut Parts,
    state: &S,
  ) -> std::result::Result<Self, Self::Rejection> {
    let bearer = parts
      .extract::<TypedHeader<Authorization<Bearer>>>()
      .await
      .ok()
      .filter(|TypedHeader(Authorization(b))| b.token().starts_with(TOKEN_PREFIX));
    let Some(TypedHeader(Authorization(bearer))) = bearer else {
      let auth = JwtAuth::<P>::from_request_parts(parts, state).await?;
      return Ok(Self {
        user_id: auth.user_id,
        rules: TokenRules(None),
        _perm: PhantomData,
      });
    };
    let db = parts.extract_state::<Connection>().await;
    let Some((caller, rules)) = authenticate(&db, bearer.token()).await? else {
      bail!(UNAUTHORIZED, "invalid token");
    };
    P::check(&db, caller.user, parts).await?;
    Ok(Self {
      user_id: caller.user,
      rules,
      _perm: PhantomData,
    })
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
