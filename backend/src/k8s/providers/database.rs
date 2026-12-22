//! A database per app.
use std::collections::BTreeMap;

use kube::ResourceExt;
use serde_json::json;

use super::{Check, Contribution, Integration, PlanResult, ReadyWhen, owned, secret_env};
use crate::k8s::crd::{App, DatabaseClaim, DatabaseProviderSpec};

pub const CONDITION: &str = "Database";

pub const DEFAULT_URL: &str = "postgresql://{{ .Username }}:{{ .Password }}@{{ .Hostname }}:{{ .Port }}/{{ .Database }}?sslmode=disable";

impl Integration for DatabaseProviderSpec {
  type Claim = DatabaseClaim;

  fn contribute(&self, app: &App, claim: &DatabaseClaim) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    if let Some(db) = &self.db_operator {
      let templates = if !claim.env.is_empty() {
        claim.env.clone()
      } else if !db.env.is_empty() {
        db.env.clone()
      } else {
        BTreeMap::from([("DATABASE_URL".to_string(), DEFAULT_URL.to_string())])
      };
      let name = app.name_any();
      let secret = format!("{name}-db");
      let database = owned(
        app,
        "kinda.rocks/v1beta1",
        "Database",
        &name,
        json!({ "spec": {
          "instance": db.instance,
          "secretName": secret,
          // the database goes with the app
          "deletionProtected": false,
          "cleanup": true,
          "credentials": { "templates": templates.iter().map(|(name, template)| json!({
            "name": name, "template": template, "secret": true,
          })).collect::<Vec<_>>() },
        }}),
      );
      out.checks.push(Check::on(
        CONDITION,
        &database,
        ReadyWhen::FieldTrue("/status/status"),
      ));
      out.objects.push(database);
      out.env = templates
        .keys()
        .map(|key| secret_env(key, &secret, key))
        .collect();
    }
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use super::*;
  use crate::k8s::{
    crd::DbOperator,
    providers::test::{app, find},
  };

  fn spec(env: BTreeMap<String, String>) -> DatabaseProviderSpec {
    DatabaseProviderSpec {
      db_operator: Some(DbOperator {
        instance: "postgres".into(),
        env,
      }),
      ..Default::default()
    }
  }

  #[test]
  fn db_operator_creates_database_with_default_url() {
    let out = spec(BTreeMap::new())
      .contribute(&app(json!({ "image": "nginx" })), &DatabaseClaim::default())
      .unwrap();
    let db = find(&out.objects, "Database", "web");
    assert_eq!(db.data["spec"]["instance"], "postgres");
    assert_eq!(db.data["spec"]["secretName"], "web-db");
    assert_eq!(db.data["spec"]["deletionProtected"], false);
    let templates = &db.data["spec"]["credentials"]["templates"];
    assert_eq!(templates[0]["name"], "DATABASE_URL");
    assert_eq!(templates[0]["template"], DEFAULT_URL);
    assert_eq!(out.env[0].name, "DATABASE_URL");
    let selector = out.env[0]
      .value_from
      .as_ref()
      .unwrap()
      .secret_key_ref
      .as_ref();
    assert_eq!(selector.unwrap().name, "web-db");
    assert_eq!(out.checks[0].ready, ReadyWhen::FieldTrue("/status/status"));
  }

  #[test]
  fn claim_templates_override_provider_templates() {
    let provider = BTreeMap::from([("PG_URL".to_string(), "p".to_string())]);
    let a = app(json!({ "image": "nginx" }));
    let out = spec(provider.clone())
      .contribute(&a, &DatabaseClaim::default())
      .unwrap();
    assert_eq!(out.env[0].name, "PG_URL");

    let claim = DatabaseClaim {
      provider: None,
      env: BTreeMap::from([("DB".to_string(), "c".to_string())]),
    };
    let out = spec(provider).contribute(&a, &claim).unwrap();
    assert_eq!(out.env.len(), 1);
    assert_eq!(out.env[0].name, "DB");
  }
}
