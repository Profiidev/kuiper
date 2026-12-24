//! Operator that runs apps described by `App` resources. It runs inside the web server and
//! never takes it down: without a cluster it only logs an error.
use std::{fmt::Debug, sync::Arc, time::Duration};

use centaurus::{
  db::init::Connection,
  error::{ErrorReport, Result},
};
use chrono::Utc;
use futures_util::StreamExt;
use k8s_openapi::{
  api::apps::v1::Deployment,
  apiextensions_apiserver::pkg::apis::apiextensions::v1::CustomResourceDefinition,
  apimachinery::pkg::apis::meta::v1::{Condition, Time},
  jiff::Timestamp,
};
use kube::{
  Api, Client, Resource, ResourceExt,
  api::{ListParams, Patch, PatchParams},
  core::{ClusterResourceScope, object::HasStatus},
  runtime::{
    Controller, WatchStreamExt,
    controller::Action,
    events::{Event, EventType, Recorder, Reporter},
    finalizer,
    reflector::{self, ObjectRef, Store},
    wait::{await_condition, conditions},
    watcher,
  },
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use tokio::time::timeout;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::{
  db::DBTrait,
  registry::{Registry, cleanup},
  utils::{UpdateMessage, Updater},
};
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
const RESYNC: Duration = Duration::from_secs(5 * 60);
const RETRY: Duration = Duration::from_secs(10);
const HISTORY: usize = 20;

pub struct Context {
  pub client: Client,
  pub updater: Updater,
  /// Registries reached via plain HTTP.
  pub insecure_registries: Vec<String>,
  /// The only namespace with apps, Kuiper needs no rights elsewhere.
  pub namespace: String,
  pub stores: Stores,
  /// Writes events on the apps, the UI shows them with the events of their objects.
  pub recorder: Recorder,
  /// The built-in registry, if it is on.
  pub registry: Option<Registry>,
  /// Mirrors the app names for the token rules.
  pub db: Connection,
}

/// Caches of the watched objects, shared by the controllers and the API.
#[derive(Clone)]
pub struct Stores {
  pub apps: Store<App>,
  /// Deployments of the apps namespace.
  pub deployments: Store<Deployment>,
  pub ingress: Store<IngressProvider>,
  pub cert: Store<CertProvider>,
  pub dns: Store<DnsProvider>,
  pub database: Store<DatabaseProvider>,
  pub storage: Store<StorageProvider>,
  pub secret: Store<SecretProvider>,
  pub oidc: Store<OidcProvider>,
  pub network: Store<NetworkPolicyProvider>,
}

/// Waits for the first full list of a store, a store that is not ready looks empty.
pub async fn ready<K>(store: &Store<K>) -> Result<()>
where
  K: Resource + Clone + 'static,
  K::DynamicType: Eq + std::hash::Hash + Clone,
{
  timeout(Duration::from_secs(30), store.wait_until_ready())
    .await
    .map_err(std::io::Error::other)?
    .map_err(std::io::Error::other)?;
  Ok(())
}

/// The cached objects of a store sorted by name, like a list from the API.
pub async fn cached<K>(store: &Store<K>) -> Result<Vec<Arc<K>>>
where
  K: Resource + Clone + 'static,
  K::DynamicType: Eq + std::hash::Hash + Clone,
{
  ready(store).await?;
  let mut objects = store.state();
  objects.sort_by_key(|o| o.name_any());
  Ok(objects)
}

pub async fn client() -> kube::Result<Client> {
  // the dependencies enable several rustls providers, so none is picked automatically
  rustls::crypto::aws_lc_rs::default_provider()
    .install_default()
    .ok();
  Client::try_default().await
}

/// Starts the controllers in the background and returns their caches. Failures never affect
/// the web server.
pub fn spawn(
  client: Client,
  updater: Updater,
  insecure_registries: Vec<String>,
  namespace: String,
  registry: Option<Registry>,
  db: Connection,
) -> Stores {
  let (ingress_c, ingress) = provider_controller::<IngressProvider>(&client);
  let (cert_c, cert) = provider_controller::<CertProvider>(&client);
  let (dns_c, dns) = provider_controller::<DnsProvider>(&client);
  let (database_c, database) = provider_controller::<DatabaseProvider>(&client);
  let (storage_c, storage) = provider_controller::<StorageProvider>(&client);
  let (secret_c, secret) = provider_controller::<SecretProvider>(&client);
  let (oidc_c, oidc) = provider_controller::<OidcProvider>(&client);
  let (network_c, network) = provider_controller::<NetworkPolicyProvider>(&client);

  // the controller reacts to deployment changes and the status reads them from the cache
  let (deployments, writer) = reflector::store();
  let deployment_events = reflector::reflector(
    writer,
    watcher(
      Api::<Deployment>::namespaced(client.clone(), &namespace),
      watcher::Config::default(),
    ),
  )
  .touched_objects();
  let controller = Controller::new(
    Api::<App>::namespaced(client.clone(), &namespace),
    watcher::Config::default(),
  )
  .owns_stream(deployment_events);
  let apps = controller.store();
  let controller = on_provider_change::<IngressProvider>(controller, &client, apps.clone());
  let controller = on_provider_change::<CertProvider>(controller, &client, apps.clone());
  let controller = on_provider_change::<DnsProvider>(controller, &client, apps.clone());
  let controller = on_provider_change::<DatabaseProvider>(controller, &client, apps.clone());
  let controller = on_provider_change::<StorageProvider>(controller, &client, apps.clone());
  let controller = on_provider_change::<SecretProvider>(controller, &client, apps.clone());
  let controller = on_provider_change::<OidcProvider>(controller, &client, apps.clone());
  let controller = on_provider_change::<NetworkPolicyProvider>(controller, &client, apps.clone());

  let stores = Stores {
    apps,
    deployments,
    ingress,
    cert,
    dns,
    database,
    storage,
    secret,
    oidc,
    network,
  };
  let recorder = Recorder::new(
    client.clone(),
    Reporter {
      controller: "kuiper".into(),
      instance: None,
    },
  );
  let ctx = Arc::new(Context {
    recorder,
    client,
    updater,
    insecure_registries,
    namespace,
    stores: stores.clone(),
    registry,
    db,
  });

  info!("Starting Kubernetes controller");
  tokio::spawn(async move {
    tokio::join!(
      run_apps(controller, ctx.clone()),
      run_provider(ingress_c, ctx.clone()),
      run_provider(cert_c, ctx.clone()),
      run_provider(dns_c, ctx.clone()),
      run_provider(database_c, ctx.clone()),
      run_provider(storage_c, ctx.clone()),
      run_provider(secret_c, ctx.clone()),
      run_provider(oidc_c, ctx.clone()),
      run_provider(network_c, ctx),
    );
  });
  stores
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
  /// The proxy setting of hosts that choose none, `None` if apps cannot choose one, see
  /// [`crd::Host::proxied`].
  fn proxied(&self) -> Option<bool> {
    None
  }
  /// Apps may choose per host whether traffic is proxied.
  fn proxy(&self) -> bool {
    self.proxied().is_some()
  }
}

macro_rules! provider_kind {
  ($kind:ty, $spec:ty, |$s:ident| $crds:expr) => {
    provider_kind!($kind, $spec, |$s| $crds, |_p| None);
  };
  ($kind:ty, $spec:ty, |$s:ident| $crds:expr, |$p:ident| $proxy:expr) => {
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

      fn proxied(&self) -> Option<bool> {
        let $p = &self.spec;
        $proxy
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
provider_kind!(DnsProvider, crd::DnsProviderSpec, |_s| vec![], |p| {
  p.external_dns.as_ref().and_then(|d| d.cloudflare_proxied)
});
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
  "groups.positron.profidev.io",
  "oauthclients.positron.profidev.io",
  "oauthclientaccesses.positron.profidev.io",
]);
provider_kind!(
  NetworkPolicyProvider,
  crd::NetworkPolicyProviderSpec,
  |_s| vec!["ciliumnetworkpolicies.cilium.io"]
);

async fn list<P: ProviderKind>(store: &Store<P>) -> Result<Vec<(String, P::Spec)>> {
  Ok(
    cached(store)
      .await?
      .iter()
      .map(|p| (p.name_any(), p.spec().clone()))
      .collect(),
  )
}

pub async fn load_providers(stores: &Stores) -> Result<Providers> {
  Ok(Providers {
    ingress: list(&stores.ingress).await?,
    cert: list(&stores.cert).await?,
    dns: list(&stores.dns).await?,
    database: list(&stores.database).await?,
    storage: list(&stores.storage).await?,
    secret: list(&stores.secret).await?,
    oidc: list(&stores.oidc).await?,
    network: list(&stores.network).await?,
  })
}

fn provider_controller<P: ProviderKind>(client: &Client) -> (Controller<P>, Store<P>) {
  let controller = Controller::new(Api::<P>::all(client.clone()), watcher::Config::default());
  let store = controller.store();
  (controller, store)
}

async fn run_provider<P: ProviderKind>(controller: Controller<P>, ctx: Arc<Context>) {
  controller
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

async fn run_apps(controller: Controller<App>, ctx: Arc<Context>) {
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
  let api: Api<App> = Api::namespaced(ctx.client.clone(), &ctx.namespace);

  let action = finalizer(&api, FINALIZER, app.clone(), |event| async {
    match event {
      finalizer::Event::Apply(app) => apply_app(&api, &app, &ctx).await,
      finalizer::Event::Cleanup(app) => cleanup_app(&app, &ctx).await,
    }
  })
  .await;
  // the pod log is not visible in the UI, the events of the app are
  if let Err(e) = &action {
    warn_event(&ctx, &app, "ReconcileFailed", e.to_string()).await;
  }
  Ok(action?)
}

/// A warning event on the app, failures to write it are only logged.
async fn warn_event(ctx: &Context, app: &App, reason: &str, note: String) {
  let event = Event {
    type_: EventType::Warning,
    reason: reason.into(),
    note: Some(note),
    action: "Reconcile".into(),
    secondary: None,
  };
  if let Err(e) = ctx.recorder.publish(&event, &app.object_ref(&())).await {
    warn!(
      "Writing the event {reason} of App {} failed: {e}",
      app.name_any()
    );
  }
}

/// Image and Ready conditions that newly report a failure, each gets an event.
pub fn new_failures<'a>(current: &[Condition], next: &'a [Condition]) -> Vec<&'a Condition> {
  next
    .iter()
    .filter(|c| {
      matches!(c.type_.as_str(), "Image" | "Ready")
        && c.status == "False"
        && c.reason != "Progressing"
    })
    .filter(|c| {
      !current
        .iter()
        .any(|o| o.type_ == c.type_ && o.reason == c.reason && o.message == c.message)
    })
    .collect()
}

/// Owner references delete the objects of the app, only the UI needs to know.
async fn cleanup_app(app: &App, ctx: &Context) -> Result<Action> {
  // the token rules of the app go with it
  ctx.db.app().delete(&app.name_any()).await?;
  // its repositories go with the app
  if let Some(registry) = &ctx.registry {
    registry.trigger_cleanup();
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
  // also fills in apps that were applied with kubectl or existed before the table
  ctx.db.app().ensure(&app.name_any()).await?;
  let client = &ctx.client;
  let namespace = app.namespace().unwrap_or_default();

  let wanted: Vec<(String, usize)> = app
    .spec
    .secrets
    .generate
    .iter()
    .map(|g| (g.key.clone(), g.length))
    .collect();
  secrets::ensure(client, app, &render::generated_secret(app), &wanted).await?;
  // shortcut: removes the webhook token of Kuiper 0.1, drop once no install has one
  secrets::delete(client, app, &render::old_webhook_secret(app)).await?;

  // images of the built-in registry are pulled with the app's own login
  let own = ctx
    .registry
    .as_ref()
    .and_then(|r| r.repository(&app.spec.image).map(|repo| (r, repo)));
  // the app's pull login only covers the image of its own name
  let foreign = own
    .as_ref()
    .filter(|(_, repo)| *repo != app.name_any())
    .map(|(r, _)| {
      format!(
        "the app can only use the registry image {}/{}",
        r.host(),
        app.name_any()
      )
    });
  let own = own.filter(|_| foreign.is_none());
  let mut planned = app.clone();
  if let Some((registry, _)) = own {
    let name = render::registry_secret(app);
    secrets::ensure_pull(client, app, &name, registry.host()).await?;
    planned.spec.image_pull_secrets.push(name);
  }

  let resolved = if let Some(message) = foreign {
    Some(Err(message))
  } else if needs_resolve(app) {
    let result = match own {
      Some((registry, ref repo)) => registry.resolve(repo, &app.spec.image).await,
      None => {
        registry::resolve(
          client,
          &namespace,
          &app.spec.image,
          &app.spec.image_pull_secrets,
          &ctx.insecure_registries,
        )
        .await
      }
    };
    Some(result.map_err(|e| e.error.to_string()))
  } else {
    None
  };
  let image = image_plan(app, resolved, &Utc::now().to_rfc3339());
  if let Some((registry, repo)) = own
    && let Some(digest) = &image.status.digest
    && app.status.as_ref().and_then(|s| s.digest.as_ref()) != Some(digest)
    && let Err(e) = cleanup::protect(registry, &repo, digest).await
  {
    warn!("Failed to protect image {repo}@{digest}: {}", e.error);
  }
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

  let providers = load_providers(&ctx.stores).await?;
  let ready = match render::plan(&planned, &providers, &image.image) {
    Ok(plan) => match deploy(app, plan, &mut status, &mut push, ctx).await {
      Ok(ready) => {
        push(
          "Ready",
          ready,
          if ready { "Ready" } else { "Progressing" },
          String::new(),
        );
        ready
      }
      // shown on the app, else the status of the last spec that applied stays
      Err(e) => {
        warn!("Applying App {} failed: {}", app.name_any(), e.error);
        push("Ready", false, "ApplyFailed", e.error.to_string());
        false
      }
    },
    Err(e) => {
      let (reason, message) = match e {
        PlanError::Pending(m) => ("Pending", m),
        PlanError::Invalid(m) => ("Invalid", m),
      };
      push("Ready", false, reason, message);
      false
    }
  };
  for failure in new_failures(&current.conditions, &conditions) {
    warn_event(ctx, app, &failure.reason, failure.message.clone()).await;
  }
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
    apply::apply(client, app, object.clone()).await?;
  }
  apply::prune(client, app, &plan.objects).await?;

  status.urls = plan.urls;

  let available = ctx
    .stores
    .deployments
    .get(&ObjectRef::new(&app.name_any()).within(&namespace))
    .and_then(|d| d.status.clone())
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
        let object = format!("{} {}", check.kind, check.name);
        waiting.push(match check.problem(&status) {
          Some(problem) => format!("{object} ({problem})"),
          None => object,
        });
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
  fn only_new_failures_get_events() {
    let c = |type_, ok, reason: &str, message: &str| {
      condition(&[], type_, ok, reason, message.into(), Some(1))
    };
    let failed = c("Ready", false, "ApplyFailed", "denied");
    let next = [
      failed.clone(),
      c("Image", false, "ResolveFailed", "no such image"),
      c("Deployment", false, "Progressing", "0/1"),
      c("Oidc", false, "Waiting", "waiting for OAuthClient web"),
    ];
    let reasons = |current: &[Condition]| -> Vec<String> {
      new_failures(current, &next)
        .iter()
        .map(|c| c.reason.clone())
        .collect()
    };
    assert_eq!(reasons(&[]), ["ApplyFailed", "ResolveFailed"]);
    // the same failure again is no new event, another message is
    assert_eq!(reasons(&[failed]), ["ResolveFailed"]);
    assert_eq!(
      reasons(&[c("Ready", false, "ApplyFailed", "other")]),
      ["ApplyFailed", "ResolveFailed"]
    );
    let progressing = [c("Ready", false, "Progressing", "")];
    assert!(new_failures(&[], &progressing).is_empty());
  }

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
