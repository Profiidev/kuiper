//! Server-side apply of rendered objects and removal of objects that are no longer rendered.
use std::collections::BTreeSet;

use centaurus::error::Result;
use kube::{
  Api, Client, Resource, ResourceExt,
  api::{
    ApiResource, DeleteParams, DynamicObject, GroupVersionKind, ListParams, Patch, PatchParams,
  },
};
use serde_json::Value;
use tracing::debug;

use super::{
  crd::{App, ForeignRef},
  render::APP_LABEL,
};

pub const MANAGER: &str = "kuiper";
const MANAGED_BY: &str = "app.kubernetes.io/managed-by";
const NAMESPACE_LABEL: &str = "kuiper.profidev.io/app-namespace";

/// Kinds Kuiper renders into the namespace of an app, as `(apiVersion, kind)`.
const OWNED_KINDS: &[(&str, &str)] = &[
  ("v1", "ConfigMap"),
  ("v1", "PersistentVolumeClaim"),
  ("v1", "Service"),
  ("apps/v1", "Deployment"),
  ("networking.k8s.io/v1", "Ingress"),
  ("cert-manager.io/v1", "Certificate"),
  ("kinda.rocks/v1beta1", "Database"),
  ("garage.rajsingh.info/v1beta1", "GarageKey"),
  ("external-secrets.io/v1", "ExternalSecret"),
  ("positron.profidev.io/v1alpha1", "OAuthClient"),
  ("positron.profidev.io/v1alpha1", "OAuthClientAccess"),
  ("traefik.io/v1alpha1", "Middleware"),
  ("traefik.io/v1alpha1", "TLSOption"),
  ("cilium.io/v2", "CiliumNetworkPolicy"),
];

pub fn resource(api_version: &str, kind: &str) -> ApiResource {
  let (group, version) = api_version.rsplit_once('/').unwrap_or(("", api_version));
  ApiResource::from_gvk(&GroupVersionKind::gvk(group, version, kind))
}

fn api(
  client: &Client,
  api_version: &str,
  kind: &str,
  namespace: Option<&str>,
) -> Api<DynamicObject> {
  let resource = resource(api_version, kind);
  match namespace {
    Some(ns) => Api::namespaced_with(client.clone(), ns, &resource),
    None => Api::all_with(client.clone(), &resource),
  }
}

fn selector(app: &App) -> String {
  format!("{MANAGED_BY}={MANAGER},{APP_LABEL}={}", app.name_any())
}

/// Adds the labels of the app and, for objects in its namespace, the app as owner.
pub fn prepare(app: &App, mut object: DynamicObject, owned: bool) -> DynamicObject {
  let labels = object.labels_mut();
  labels.insert(MANAGED_BY.into(), MANAGER.into());
  labels.insert(APP_LABEL.into(), app.name_any());
  if owned {
    if let Some(owner) = app.controller_owner_ref(&()) {
      object.owner_references_mut().push(owner);
    }
  } else {
    let namespace = app.namespace().unwrap_or_default();
    object
      .labels_mut()
      .insert(NAMESPACE_LABEL.into(), namespace);
  }
  object
}

pub fn foreign_ref(object: &DynamicObject) -> ForeignRef {
  let types = object.types.clone().unwrap_or_default();
  ForeignRef {
    api_version: types.api_version,
    kind: types.kind,
    namespace: object.namespace().unwrap_or_default(),
    name: object.name_any(),
  }
}

pub async fn apply(client: &Client, app: &App, object: DynamicObject, owned: bool) -> Result<()> {
  let object = prepare(app, object, owned);
  let types = object.types.clone().unwrap_or_default();
  let api = api(
    client,
    &types.api_version,
    &types.kind,
    object.namespace().as_deref(),
  );
  api
    .patch(
      &object.name_any(),
      &PatchParams::apply(MANAGER).force(),
      &Patch::Apply(&object),
    )
    .await?;
  Ok(())
}

/// Deletes objects of the app in its namespace that are not in `desired`.
pub async fn prune(client: &Client, app: &App, desired: &[DynamicObject]) -> Result<()> {
  let namespace = app.namespace().unwrap_or_default();
  let keep: BTreeSet<(String, String)> = desired
    .iter()
    .map(|o| (o.types.clone().unwrap_or_default().kind, o.name_any()))
    .collect();
  let params = ListParams::default().labels(&selector(app));
  for (api_version, kind) in OWNED_KINDS {
    let api = api(client, api_version, kind, Some(&namespace));
    let existing = match api.list_metadata(&params).await {
      Ok(list) => list,
      // the CRD of the kind is not installed
      Err(kube::Error::Api(e)) if e.code == 404 => continue,
      Err(e) => return Err(e.into()),
    };
    for object in existing {
      let name = object.name_any();
      if !keep.contains(&(kind.to_string(), name.clone())) {
        debug!("Pruning {kind} {namespace}/{name}");
        delete_opt(&api, &name).await?;
      }
    }
  }
  Ok(())
}

pub async fn delete_foreign(client: &Client, foreign: &ForeignRef) -> Result<()> {
  let api = api(
    client,
    &foreign.api_version,
    &foreign.kind,
    Some(&foreign.namespace),
  );
  delete_opt(&api, &foreign.name).await
}

async fn delete_opt(api: &Api<DynamicObject>, name: &str) -> Result<()> {
  match api.delete(name, &DeleteParams::background()).await {
    Ok(_) => Ok(()),
    Err(kube::Error::Api(e)) if e.code == 404 => Ok(()),
    Err(e) => Err(e.into()),
  }
}

/// Status of an object, `Null` if it does not exist.
pub async fn status(
  client: &Client,
  api_version: &str,
  kind: &str,
  namespace: Option<&str>,
  name: &str,
) -> Result<Value> {
  let api = api(client, api_version, kind, namespace);
  match api.get_opt(name).await {
    Ok(object) => Ok(object.map_or(Value::Null, |o| o.data["status"].clone())),
    Err(kube::Error::Api(e)) if e.code == 404 => Ok(Value::Null),
    Err(e) => Err(e.into()),
  }
}

#[cfg(test)]
mod test {
  use serde_json::json;

  use super::*;
  use crate::k8s::providers::{object, test::app};

  #[test]
  fn plurals_match_the_crds() {
    let plural = |v, k| resource(v, k).plural;
    assert_eq!(plural("networking.k8s.io/v1", "Ingress"), "ingresses");
    assert_eq!(
      plural("positron.profidev.io/v1alpha1", "OAuthClientAccess"),
      "oauthclientaccesses"
    );
    assert_eq!(
      plural("cilium.io/v2", "CiliumNetworkPolicy"),
      "ciliumnetworkpolicies"
    );
    assert_eq!(
      plural("v1", "PersistentVolumeClaim"),
      "persistentvolumeclaims"
    );
    assert_eq!(plural("traefik.io/v1alpha1", "TLSOption"), "tlsoptions");
    assert_eq!(resource("v1", "Service").group, "");
  }

  #[test]
  fn prepare_labels_and_owns() {
    let app = app(json!({ "image": "nginx" }));
    let obj = object("v1", "ConfigMap", Some("apps"), "cm", json!({}));
    let owned = prepare(&app, obj.clone(), true);
    assert_eq!(owned.labels()[APP_LABEL], "web");
    assert_eq!(owned.labels()[MANAGED_BY], MANAGER);
    let owner = &owned.owner_references()[0];
    assert_eq!(owner.kind, "App");
    assert_eq!(owner.controller, Some(true));

    let foreign = prepare(&app, obj, false);
    assert!(foreign.owner_references().is_empty());
    assert_eq!(foreign.labels()[NAMESPACE_LABEL], "apps");
    assert_eq!(
      selector(&app),
      "app.kubernetes.io/managed-by=kuiper,kuiper.profidev.io/app=web"
    );
  }
}
