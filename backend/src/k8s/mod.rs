//! Operator that runs apps described by `App` resources. It runs inside the web server and
//! never takes it down: without a cluster it only logs an error.
use std::{fmt::Debug, sync::Arc, time::Duration};

use centaurus::error::{ErrorReport, Result};
use chrono::Utc;
use futures_util::StreamExt;
use k8s_openapi::{
  api::{apps::v1::Deployment, core::v1::Namespace},
  apiextensions_apiserver::pkg::apis::apiextensions::v1::CustomResourceDefinition,
  apimachinery::pkg::apis::meta::v1::{Condition, Time},
  jiff::Timestamp,
};
use kube::{
  Api, Client, Resource, ResourceExt,
  api::{DeleteParams, ListParams, Patch, PatchParams},
  core::{ClusterResourceScope, object::HasStatus},
  runtime::{
    Controller,
    controller::Action,
    finalizer,
    reflector::{ObjectRef, Store},
    wait::{await_condition, conditions},
    watcher,
  },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use tokio::time::timeout;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use crate::utils::{UpdateMessage, Updater};
use crd::{
  App, AppStatus, CertProvider, DatabaseProvider, Deploy, DnsProvider, IngressProvider,
  NetworkPolicyProvider, OidcProvider, ProviderStatus, SecretProvider, StorageProvider,
};
use providers::{Check, PlanError};
use render::{Plan, Providers};

pub mod apply;
pub mod crd;
pub mod providers;
pub mod registry;
pub mod render;
pub mod secrets;

const FINALIZER: &str = "kuiper.profidev.io/finalizer";
/// Set by the webhook or the UI to resolve the digest of the image again.
pub const REDEPLOY_ANNOTATION: &str = "kuiper.profidev.io/redeploy-at";
/// Namespaces Kuiper created for an app carry its name and are deleted with it.
pub const OWNER_LABEL: &str = "kuiper.profidev.io/owner-app";
const RESYNC: Duration = Duration::from_secs(5 * 60);
const RETRY: Duration = Duration::from_secs(10);
const HISTORY: usize = 20;

pub struct Context {
  pub client: Client,
  pub updater: Updater,
  /// Registries reached via plain HTTP.
  pub insecure_registries: Vec<String>,
}

pub async fn client() -> kube::Result<Client> {
  // the dependencies enable several rustls providers, so none is picked automatically
  rustls::crypto::aws_lc_rs::default_provider()
    .install_default()
    .ok();
  Client::try_default().await
}

/// Starts the controllers in the background. Failures never affect the web server.
pub fn spawn(updater: Updater, insecure_registries: Vec<String>) {
  tokio::spawn(async move {
    let client = match client().await {
      Ok(client) => client,
      Err(e) => {
        error!("Kubernetes controller disabled, failed to create client: {e}");
        return;
      }
    };
    let ctx = Arc::new(Context {
      client,
      updater,
      insecure_registries,
    });

    info!("Starting Kubernetes controller");
    tokio::join!(
      run_apps(ctx.clone()),
      run_provider::<IngressProvider>(ctx.clone()),
      run_provider::<CertProvider>(ctx.clone()),
      run_provider::<DnsProvider>(ctx.clone()),
      run_provider::<DatabaseProvider>(ctx.clone()),
      run_provider::<StorageProvider>(ctx.clone()),
      run_provider::<SecretProvider>(ctx.clone()),
      run_provider::<OidcProvider>(ctx.clone()),
      run_provider::<NetworkPolicyProvider>(ctx),
    );
  });
}

/// Prints the CRDs or applies them to the current cluster.
pub async fn crds(apply: bool) -> Result<()> {
  let crds = crd::all();
  if !apply {
    for crd in crds {
      let yaml = serde_saphyr::to_string(&crd).map_err(std::io::Error::other)?;
      println!("---\n{yaml}");
    }
    return Ok(());
  }

  let api: Api<CustomResourceDefinition> = Api::all(client().await?);
  for crd in crds {
    let name = crd.name_any();
    api
      .patch(
        &name,
        &PatchParams::apply(apply::MANAGER).force(),
        &Patch::Apply(&crd),
      )
      .await?;
    timeout(
      Duration::from_secs(30),
      await_condition(api.clone(), &name, conditions::is_crd_established()),
    )
    .await
    .map_err(std::io::Error::other)??;
    info!("Applied CRD {name}");
  }
  Ok(())
}

/// A cluster-scoped provider kind.
pub trait ProviderKind:
  Resource<DynamicType = (), Scope = ClusterResourceScope>
  + HasStatus<Status = ProviderStatus>
  + Clone
  + Debug
  + Serialize
  + DeserializeOwned
  + Send
  + Sync
  + 'static
{
  type Spec: Clone;

  fn spec(&self) -> &Self::Spec;
  fn is_default(&self) -> bool;
  fn variant(&self) -> &'static str;
  /// CRDs the variant creates objects of.
  fn required_crds(&self) -> Vec<&'static str>;
}

macro_rules! provider_kind {
  ($kind:ty, $spec:ty, |$s:ident| $crds:expr) => {
    impl ProviderKind for $kind {
      type Spec = $spec;

      fn spec(&self) -> &$spec {
        &self.spec
      }

      fn is_default(&self) -> bool {
        self.spec.default
      }

      fn variant(&self) -> &'static str {
        self.spec.variant()
      }

      fn required_crds(&self) -> Vec<&'static str> {
        let $s = &self.spec;
        $crds
      }
    }
  };
}

provider_kind!(IngressProvider, crd::IngressProviderSpec, |_s| vec![]);
provider_kind!(CertProvider, crd::CertProviderSpec, |s| {
  if s.cert_manager.is_some() {
    vec!["certificates.cert-manager.io"]
  } else {
    vec![]
  }
});
provider_kind!(DnsProvider, crd::DnsProviderSpec, |_s| vec![]);
provider_kind!(DatabaseProvider, crd::DatabaseProviderSpec, |_s| vec![
  "databases.kinda.rocks"
]);
provider_kind!(StorageProvider, crd::StorageProviderSpec, |_s| vec![
  "garagebuckets.garage.rajsingh.info",
  "garagekeys.garage.rajsingh.info",
  "garagereferencegrants.garage.rajsingh.info",
]);
provider_kind!(SecretProvider, crd::SecretProviderSpec, |_s| vec![
  "externalsecrets.external-secrets.io"
]);
provider_kind!(OidcProvider, crd::OidcProviderSpec, |_s| vec![
  "oauthclients.positron.profidev.io",
  "oauthclientaccesses.positron.profidev.io",
]);
provider_kind!(
  NetworkPolicyProvider,
  crd::NetworkPolicyProviderSpec,
  |_s| vec!["ciliumnetworkpolicies.cilium.io"]
);

async fn list<P: ProviderKind>(client: &Client) -> Result<Vec<(String, P::Spec)>> {
  let api: Api<P> = Api::all(client.clone());
  Ok(
    api
      .list(&ListParams::default())
      .await?
      .into_iter()
      .map(|p| (p.name_any(), p.spec().clone()))
      .collect(),
  )
}

pub async fn load_providers(client: &Client) -> Result<Providers> {
  Ok(Providers {
    ingress: list::<IngressProvider>(client).await?,
    cert: list::<CertProvider>(client).await?,
    dns: list::<DnsProvider>(client).await?,
    database: list::<DatabaseProvider>(client).await?,
    storage: list::<StorageProvider>(client).await?,
    secret: list::<SecretProvider>(client).await?,
    oidc: list::<OidcProvider>(client).await?,
    network: list::<NetworkPolicyProvider>(client).await?,
  })
}

async fn run_provider<P: ProviderKind>(ctx: Arc<Context>) {
  Controller::new(
    Api::<P>::all(ctx.client.clone()),
    watcher::Config::default(),
  )
  .run(reconcile_provider::<P>, error_policy, ctx)
  .for_each(|result| async move {
    if let Err(e) = result {
      warn!("Kubernetes controller for {} failed: {e}", P::kind(&()));
    }
  })
  .await;
}

fn error_policy<K>(_: Arc<K>, _: &ErrorReport, _: Arc<Context>) -> Action {
  Action::requeue(RETRY)
}

async fn reconcile_provider<P: ProviderKind>(
  provider: Arc<P>,
  ctx: Arc<Context>,
) -> Result<Action> {
  let api: Api<P> = Api::all(ctx.client.clone());
  let crds: Api<CustomResourceDefinition> = Api::all(ctx.client.clone());

  let mut missing = Vec::new();
  for crd in provider.required_crds() {
    if crds.get_opt(crd).await?.is_none() {
      missing.push(crd);
    }
  }
  let other_default = provider.is_default()
    && api
      .list(&ListParams::default())
      .await?
      .iter()
      .any(|p| p.is_default() && p.uid() != provider.uid());

  let (ready, reason, message) = if !missing.is_empty() {
    (
      false,
      "MissingCrd",
      format!("CRDs not installed: {}", missing.join(", ")),
    )
  } else if other_default {
    (
      false,
      "MultipleDefaults",
      "another provider of this kind is the default".into(),
    )
  } else {
    (
      true,
      "Available",
      format!("{} provider", provider.variant()),
    )
  };

  let current = provider.status().cloned().unwrap_or_default();
  let generation = provider.meta().generation;
  let next = ProviderStatus {
    observed_generation: generation,
    conditions: vec![condition(
      &current.conditions,
      "Ready",
      ready,
      reason,
      message,
      generation,
    )],
  };
  if next != current {
    api
      .patch_status(
        &provider.name_any(),
        &PatchParams::default(),
        &Patch::Merge(json!({ "status": next })),
      )
      .await?;
    ctx.updater.broadcast(UpdateMessage::Provider).await;
  }
  Ok(Action::requeue(if ready { RESYNC } else { RETRY }))
}

/// Watches the providers of a kind and reconciles all apps when one changes.
fn on_provider_change<P: ProviderKind>(
  controller: Controller<App>,
  client: &Client,
  store: Store<App>,
) -> Controller<App> {
  controller.watches(
    Api::<P>::all(client.clone()),
    watcher::Config::default(),
    move |_| {
      store
        .state()
        .into_iter()
        .map(|app| ObjectRef::from_obj(&*app))
        .collect::<Vec<_>>()
    },
  )
}

async fn run_apps(ctx: Arc<Context>) {
  let client = &ctx.client;
  // the watches retry with a backoff, so missing CRDs can be installed later
  let controller = Controller::new(Api::<App>::all(client.clone()), watcher::Config::default())
    .owns(
      Api::<Deployment>::all(client.clone()),
      watcher::Config::default(),
    );
  let store = controller.store();
  let controller = on_provider_change::<IngressProvider>(controller, client, store.clone());
  let controller = on_provider_change::<CertProvider>(controller, client, store.clone());
  let controller = on_provider_change::<DnsProvider>(controller, client, store.clone());
  let controller = on_provider_change::<DatabaseProvider>(controller, client, store.clone());
  let controller = on_provider_change::<StorageProvider>(controller, client, store.clone());
  let controller = on_provider_change::<SecretProvider>(controller, client, store.clone());
  let controller = on_provider_change::<OidcProvider>(controller, client, store.clone());
  let controller = on_provider_change::<NetworkPolicyProvider>(controller, client, store);

  controller
    .run(reconcile_app, error_policy, ctx.clone())
    .for_each(|result| async move {
      match result {
        Ok((object, _)) => debug!("Reconciled App {object}"),
        Err(e) => warn!("Kubernetes controller for App failed: {e}"),
      }
    })
    .await;
}

async fn reconcile_app(app: Arc<App>, ctx: Arc<Context>) -> Result<Action> {
  let namespace = app.namespace().unwrap_or_default();
  let api: Api<App> = Api::namespaced(ctx.client.clone(), &namespace);

  let action = finalizer(&api, FINALIZER, app, |event| async {
    match event {
      finalizer::Event::Apply(app) => apply_app(&api, &app, &ctx).await,
      finalizer::Event::Cleanup(app) => cleanup_app(&app, &ctx).await,
    }
  })
  .await?;
  Ok(action)
}

/// Deletes what owner references do not cover: foreign objects and the namespace Kuiper
/// created for the app.
async fn cleanup_app(app: &App, ctx: &Context) -> Result<Action> {
  let status = app.status.clone().unwrap_or_default();
  for foreign in &status.foreign {
    apply::delete_foreign(&ctx.client, foreign).await?;
  }
  let namespace = app.namespace().unwrap_or_default();
  let namespaces: Api<Namespace> = Api::all(ctx.client.clone());
  if let Some(ns) = namespaces.get_opt(&namespace).await?
    && ns.labels().get(OWNER_LABEL) == Some(&app.name_any())
  {
    info!("Deleting namespace {namespace} of App {}", app.name_any());
    namespaces
      .delete(&namespace, &DeleteParams::background())
      .await?;
  }
  if let Some(uid) = app.uid().and_then(|uid| uid.parse().ok()) {
    ctx.updater.broadcast(UpdateMessage::App { uid }).await;
  }
  Ok(Action::await_change())
}

/// The image to deploy and the status fields about it.
pub struct ImagePlan {
  pub image: String,
  pub status: AppStatus,
  /// Condition of the digest resolution: ok, reason, message.
  pub condition: (bool, &'static str, String),
}

/// Updates the status with the result of a digest lookup, `None` if there was none.
pub fn image_plan(
  app: &App,
  resolved: Option<std::result::Result<String, String>>,
  now: &str,
) -> ImagePlan {
  let spec_image = &app.spec.image;
  let mut status = app.status.clone().unwrap_or_default();
  let changed = status.image.as_deref() != Some(spec_image.as_str());
  let requested = app.annotations().get(REDEPLOY_ANNOTATION).cloned();

  let mut condition = (true, "Resolved", String::new());
  if let Some(resolved) = resolved {
    status.redeploy_at = requested;
    match resolved {
      Ok(digest) => {
        if changed || status.digest.as_ref() != Some(&digest) {
          let reason = if status.image.is_none() {
            "Created"
          } else if changed {
            "ImageChanged"
          } else {
            "Redeploy"
          };
          status.history.insert(
            0,
            Deploy {
              image: spec_image.clone(),
              digest: Some(digest.clone()),
              at: now.into(),
              reason: reason.into(),
            },
          );
          status.history.truncate(HISTORY);
        }
        status.digest = Some(digest);
        status.image = Some(spec_image.clone());
      }
      Err(message) => {
        condition = (false, "ResolveFailed", message);
        // a new image runs unpinned rather than not at all
        if changed {
          status.digest = None;
          status.image = Some(spec_image.clone());
        }
      }
    }
  }

  let image = match &status.digest {
    Some(digest) => registry::pinned(spec_image, digest),
    None => spec_image.clone(),
  };
  ImagePlan {
    image,
    status,
    condition,
  }
}

/// A new image, a redeploy request or a digest that was never resolved.
pub fn needs_resolve(app: &App) -> bool {
  let status = app.status.clone().unwrap_or_default();
  let requested = app.annotations().get(REDEPLOY_ANNOTATION);
  status.image.as_deref() != Some(app.spec.image.as_str())
    || status.digest.is_none()
    || (requested.is_some() && requested != status.redeploy_at.as_ref())
}

async fn apply_app(api: &Api<App>, app: &App, ctx: &Context) -> Result<Action> {
  let client = &ctx.client;
  let namespace = app.namespace().unwrap_or_default();

  let mut wanted: Vec<(String, usize)> = app
    .spec
    .secrets
    .generate
    .iter()
    .map(|g| (g.key.clone(), g.length))
    .collect();
  if !wanted.is_empty() {
    secrets::ensure(client, app, &render::generated_secret(app), &wanted).await?;
  }
  wanted = vec![(secrets::WEBHOOK_KEY.into(), 40)];
  secrets::ensure(client, app, &render::webhook_secret(app), &wanted).await?;

  let resolved = if needs_resolve(app) {
    Some(
      registry::resolve(
        client,
        &namespace,
        &app.spec.image,
        &app.spec.image_pull_secrets,
        &ctx.insecure_registries,
      )
      .await
      .map_err(|e| e.error.to_string()),
    )
  } else {
    None
  };
  let image = image_plan(app, resolved, &Utc::now().to_rfc3339());
  let mut status = image.status;
  let generation = app.meta().generation;
  let current = app.status.clone().unwrap_or_default();
  let mut conditions = Vec::new();
  let mut push = |type_: &str, ok: bool, reason: &str, message: String| {
    conditions.push(condition(
      &current.conditions,
      type_,
      ok,
      reason,
      message,
      generation,
    ));
  };
  let (ok, reason, message) = image.condition;
  push("Image", ok, reason, message);

  let providers = load_providers(client).await?;
  let ready = match render::plan(app, &providers, &image.image) {
    Ok(plan) => {
      let ready = deploy(app, plan, &mut status, &mut push, ctx).await?;
      push(
        "Ready",
        ready,
        if ready { "Ready" } else { "Progressing" },
        String::new(),
      );
      ready
    }
    Err(e) => {
      let (reason, message) = match e {
        PlanError::Pending(m) => ("Pending", m),
        PlanError::Invalid(m) => ("Invalid", m),
      };
      push("Ready", false, reason, message);
      false
    }
  };
  status.conditions = conditions;
  status.observed_generation = generation;

  if status != current {
    api
      .patch_status(
        &app.name_any(),
        &PatchParams::default(),
        &Patch::Merge(json!({ "status": status })),
      )
      .await?;
    if let Some(uid) = app.uid().and_then(|uid| uid.parse::<Uuid>().ok()) {
      ctx.updater.broadcast(UpdateMessage::App { uid }).await;
    }
  }
  Ok(Action::requeue(if ready { RESYNC } else { RETRY }))
}

/// Applies the plan, removes what is no longer rendered and reports readiness.
async fn deploy(
  app: &App,
  plan: Plan,
  status: &mut AppStatus,
  push: &mut impl FnMut(&str, bool, &str, String),
  ctx: &Context,
) -> Result<bool> {
  let client = &ctx.client;
  let namespace = app.namespace().unwrap_or_default();

  for object in &plan.objects {
    apply::apply(client, app, object.clone(), true).await?;
  }
  apply::prune(client, app, &plan.objects).await?;

  let mut foreign: Vec<_> = plan.foreign.iter().map(apply::foreign_ref).collect();
  foreign.sort();
  for object in &plan.foreign {
    apply::apply(client, app, object.clone(), false).await?;
  }
  for old in &status.foreign {
    if !foreign.contains(old) {
      apply::delete_foreign(client, old).await?;
    }
  }
  status.foreign = foreign;
  status.urls = plan.urls;

  let deployments: Api<Deployment> = Api::namespaced(client.clone(), &namespace);
  let available = deployments
    .get_opt(&app.name_any())
    .await?
    .and_then(|d| d.status)
    .and_then(|s| s.available_replicas)
    .unwrap_or(0);
  let deployment_ready = available >= app.spec.replicas;
  push(
    "Deployment",
    deployment_ready,
    if deployment_ready {
      "Available"
    } else {
      "Progressing"
    },
    format!("{available}/{} replicas available", app.spec.replicas),
  );
  let mut ready = deployment_ready;

  let mut by_condition: Vec<(&str, Vec<&Check>)> = Vec::new();
  for check in &plan.checks {
    match by_condition.iter_mut().find(|(c, _)| *c == check.condition) {
      Some((_, checks)) => checks.push(check),
      None => by_condition.push((check.condition, vec![check])),
    }
  }
  for (condition, checks) in by_condition {
    let mut waiting = Vec::new();
    for check in checks {
      let status = apply::status(
        client,
        &check.api_version,
        &check.kind,
        check.namespace.as_deref(),
        &check.name,
      )
      .await?;
      if !check.is_ready(&status) {
        waiting.push(format!("{} {}", check.kind, check.name));
      }
    }
    let ok = waiting.is_empty();
    ready &= ok;
    let message = if ok {
      String::new()
    } else {
      format!("waiting for {}", waiting.join(", "))
    };
    push(condition, ok, if ok { "Ready" } else { "Waiting" }, message);
  }
  Ok(ready)
}

/// A condition that keeps its transition time while its status does not change.
pub fn condition(
  current: &[Condition],
  type_: &str,
  ok: bool,
  reason: &str,
  message: String,
  generation: Option<i64>,
) -> Condition {
  let status = if ok { "True" } else { "False" };
  let last_transition_time = current
    .iter()
    .find(|c| c.type_ == type_ && c.status == status)
    .map_or_else(
      || Time(Timestamp::now()),
      |c| c.last_transition_time.clone(),
    );
  Condition {
    type_: type_.into(),
    status: status.into(),
    reason: reason.into(),
    message,
    observed_generation: generation,
    last_transition_time,
  }
}

#[cfg(test)]
mod test {
  use serde_json::json;

  use super::*;
  use crate::k8s::providers::test::app;

  #[test]
  fn condition_keeps_transition_time() {
    let first = condition(&[], "Ready", true, "Ready", String::new(), Some(1));
    let again = condition(
      std::slice::from_ref(&first),
      "Ready",
      true,
      "Ready",
      String::new(),
      Some(1),
    );
    assert_eq!(first, again);
    let failed = condition(
      std::slice::from_ref(&first),
      "Ready",
      false,
      "Pending",
      "x".into(),
      Some(2),
    );
    assert_eq!(failed.status, "False");
    assert_eq!(failed.message, "x");
  }

  #[test]
  fn first_deploy_pins_digest_and_records_history() {
    let app = app(json!({ "image": "nginx:1" }));
    assert!(needs_resolve(&app));
    let plan = image_plan(&app, Some(Ok("sha256:a".into())), "t1");
    assert_eq!(plan.image, "nginx:1@sha256:a");
    assert_eq!(plan.status.history.len(), 1);
    assert_eq!(plan.status.history[0].reason, "Created");
    assert!(plan.condition.0);
  }

  #[test]
  fn redeploy_rolls_only_on_new_digest() {
    let mut app = app(json!({ "image": "nginx:1" }));
    app.status = Some(image_plan(&app, Some(Ok("sha256:a".into())), "t1").status);
    assert!(!needs_resolve(&app));

    app
      .metadata
      .annotations
      .get_or_insert_default()
      .insert(REDEPLOY_ANNOTATION.into(), "r1".into());
    assert!(needs_resolve(&app));
    let same = image_plan(&app, Some(Ok("sha256:a".into())), "t2");
    assert_eq!(same.status.history.len(), 1);
    assert_eq!(same.status.redeploy_at.as_deref(), Some("r1"));
    app.status = Some(same.status);
    assert!(!needs_resolve(&app));

    app
      .metadata
      .annotations
      .get_or_insert_default()
      .insert(REDEPLOY_ANNOTATION.into(), "r2".into());
    let new = image_plan(&app, Some(Ok("sha256:b".into())), "t3");
    assert_eq!(new.image, "nginx:1@sha256:b");
    assert_eq!(new.status.history[0].reason, "Redeploy");
    assert_eq!(new.status.history.len(), 2);
  }

  #[test]
  fn image_change_and_failures() {
    let mut app = app(json!({ "image": "nginx:1" }));
    app.status = Some(image_plan(&app, Some(Ok("sha256:a".into())), "t1").status);

    // a failed lookup of the same image keeps the pinned digest
    app
      .metadata
      .annotations
      .get_or_insert_default()
      .insert(REDEPLOY_ANNOTATION.into(), "r1".into());
    let failed = image_plan(&app, Some(Err("down".into())), "t2");
    assert_eq!(failed.image, "nginx:1@sha256:a");
    assert_eq!(failed.condition.1, "ResolveFailed");

    // a new image that can not be resolved runs unpinned
    app.spec.image = "nginx:2".into();
    let unpinned = image_plan(&app, Some(Err("down".into())), "t3");
    assert_eq!(unpinned.image, "nginx:2");
    assert!(unpinned.status.digest.is_none());

    let changed = image_plan(&app, Some(Ok("sha256:c".into())), "t4");
    assert_eq!(changed.status.history[0].reason, "ImageChanged");
  }

  #[test]
  fn history_is_capped() {
    let mut app = app(json!({ "image": "nginx:1" }));
    for i in 0..30 {
      app
        .metadata
        .annotations
        .get_or_insert_default()
        .insert(REDEPLOY_ANNOTATION.into(), format!("r{i}"));
      app.status = Some(image_plan(&app, Some(Ok(format!("sha256:{i}"))), "t").status);
    }
    let history = app.status.unwrap().history;
    assert_eq!(history.len(), HISTORY);
    assert_eq!(history[0].digest.as_deref(), Some("sha256:29"));
  }
}
