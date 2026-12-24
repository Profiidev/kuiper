//! HTTP API of apps and providers. The `App` resources are the source of truth, the API only
//! reads and writes them and checks who may do so.
use std::collections::BTreeMap;

use aide::{
  OperationIo,
  axum::{
    ApiRouter,
    routing::{delete_with, get_with, post_with, put_with},
  },
};
use axum::{
  Extension, Json,
  extract::{FromRequestParts, Path, Query, WebSocketUpgrade, ws::Message},
  response::Response,
  routing::get,
};
use centaurus::{
  backend::{auth::jwt_auth::JwtAuth, middleware::rate_limiter::RateLimiter},
  bail,
  db::{init::Connection, tables::ConnectionExt},
  error::{ErrorReport, Result},
  eyre,
};
use chrono::Utc;
use futures_util::{AsyncBufReadExt, StreamExt};
use http::StatusCode;
use k8s_openapi::api::{
  core::v1::{Event, Pod, Secret},
  storage::v1::StorageClass,
};
use kube::{
  Api, Client, ResourceExt,
  api::{DeleteParams, ListParams, LogParams, Patch, PatchParams, PostParams},
  runtime::reflector::{ObjectRef, Store},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing::warn;
use uuid::Uuid;

use crate::{
  config::Config,
  db::DBTrait,
  k8s::{
    self, ProviderKind, REDEPLOY_ANNOTATION, Stores,
    crd::{App, AppSpec, AppStatus},
    render::{APP_LABEL, RESTART_ANNOTATION, values_secret, webhook_secret},
    secrets,
  },
  registry::{RegistryState, foreign_image},
  utils::Updater,
};
use access::{AppCreate, Caller, ProviderView};

pub mod access;
mod webhook;

pub fn router() -> ApiRouter {
  ApiRouter::new()
    .api_route("/", get_with(list_apps, |op| op.id("listApps")))
    .api_route("/", post_with(create_app, |op| op.id("createApp")))
    .api_route(
      "/deploys",
      get_with(list_recent_deploys, |op| op.id("listRecentDeploys")),
    )
    .api_route(
      "/principals",
      get_with(list_principals, |op| op.id("listPrincipals")),
    )
    .api_route(
      "/providers",
      get_with(list_providers, |op| op.id("listProviders")),
    )
    .api_route(
      "/storage-classes",
      get_with(list_storage_classes, |op| op.id("listStorageClasses")),
    )
    .api_route(
      "/pull-secrets",
      get_with(list_pull_secrets, |op| op.id("listPullSecrets")),
    )
    .api_route("/{name}", get_with(get_app, |op| op.id("getApp")))
    .api_route("/{name}", put_with(update_app, |op| op.id("updateApp")))
    .api_route("/{name}", delete_with(delete_app, |op| op.id("deleteApp")))
    .api_route(
      "/{name}/secrets",
      get_with(get_secrets, |op| op.id("getAppSecrets")),
    )
    .api_route(
      "/{name}/secrets",
      put_with(set_secrets, |op| op.id("setAppSecrets")),
    )
    .api_route(
      "/{name}/pods",
      get_with(list_pods, |op| op.id("listAppPods")),
    )
    .api_route(
      "/{name}/events",
      get_with(list_events, |op| op.id("listAppEvents")),
    )
    .api_route(
      "/{name}/redeploy",
      post_with(redeploy, |op| op.id("redeployApp")),
    )
    .api_route(
      "/{name}/webhook",
      get_with(get_webhook, |op| op.id("getAppWebhook")),
    )
    .api_route(
      "/{name}/webhook",
      post_with(regenerate_webhook, |op| op.id("regenerateAppWebhook")),
    )
    .route("/{name}/logs", get(logs))
}

pub fn webhook_router(rate_limiter: &mut RateLimiter) -> ApiRouter {
  webhook::router(rate_limiter)
}

/// The Kubernetes client, `None` if Kubernetes is disabled, and the namespace of the apps.
#[derive(Clone, FromRequestParts, OperationIo)]
#[from_request(via(Extension))]
pub struct Kube {
  pub client: Option<Client>,
  pub namespace: String,
  /// Caches of the operator, `None` like the client.
  pub stores: Option<Stores>,
}

impl Kube {
  /// An API for objects in the apps namespace.
  pub fn api<K>(&self) -> Result<Api<K>>
  where
    K: kube::Resource<Scope = kube::core::NamespaceResourceScope>,
    <K as kube::Resource>::DynamicType: Default,
  {
    Ok(Api::namespaced(self.client()?.clone(), &self.namespace))
  }

  pub fn client(&self) -> Result<&Client> {
    match &self.client {
      Some(client) => Ok(client),
      None => {
        bail!(SERVICE_UNAVAILABLE, "Kubernetes is disabled");
      }
    }
  }

  pub fn stores(&self) -> Result<&Stores> {
    match &self.stores {
      Some(stores) => Ok(stores),
      None => {
        bail!(SERVICE_UNAVAILABLE, "Kubernetes is disabled");
      }
    }
  }

  /// The app from the cache, from the API if it was created a moment ago.
  pub async fn app(&self, name: &str) -> Result<Option<App>> {
    let store = &self.stores()?.apps;
    k8s::ready(store).await?;
    if let Some(app) = store.get(&ObjectRef::new(name).within(&self.namespace)) {
      return Ok(Some((*app).clone()));
    }
    self.api::<App>()?.get_opt(name).await.map_err(kube_error)
  }
}

/// Keeps the status code of the API server, e.g. 404 or 409.
pub fn kube_error(e: kube::Error) -> ErrorReport {
  let status = match &e {
    kube::Error::Api(s) => {
      StatusCode::from_u16(s.code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
    }
    _ => StatusCode::INTERNAL_SERVER_ERROR,
  };
  ErrorReport::new(eyre::Report::new(e), status)
}

#[derive(Deserialize, JsonSchema)]
struct AppPath {
  name: String,
}

#[derive(Serialize, JsonSchema)]
struct AppInfo {
  name: String,
  uid: String,
  image: String,
  ready: bool,
  reason: String,
  urls: Vec<String>,
  created: Option<String>,
}

impl From<&App> for AppInfo {
  fn from(app: &App) -> Self {
    let status = app.status.clone().unwrap_or_default();
    let ready = status.conditions.iter().find(|c| c.type_ == "Ready");
    AppInfo {
      name: app.name_any(),
      uid: app.uid().unwrap_or_default(),
      image: app.spec.image.clone(),
      ready: ready.is_some_and(|c| c.status == "True"),
      reason: ready.map_or_else(|| "Pending".into(), |c| c.reason.clone()),
      urls: status.urls,
      created: app.creation_timestamp().map(|t| t.0.to_string()),
    }
  }
}

#[derive(Serialize, JsonSchema)]
struct AppDetails {
  name: String,
  uid: String,
  spec: AppSpec,
  status: AppStatus,
}

impl From<App> for AppDetails {
  fn from(app: App) -> Self {
    AppDetails {
      name: app.name_any(),
      uid: app.uid().unwrap_or_default(),
      status: app.status.clone().unwrap_or_default(),
      spec: app.spec,
    }
  }
}

/// The app if the caller may access it.
async fn load(kube: &Kube, db: &Connection, user: Uuid, path: &AppPath) -> Result<(App, Caller)> {
  let caller = Caller::load(db, user).await?;
  let Some(app) = kube.app(&path.name).await? else {
    bail!(NOT_FOUND, "app not found");
  };
  caller.check(&app)?;
  Ok((app, caller))
}

async fn list_apps(auth: JwtAuth, db: Connection, kube: Kube) -> Result<Json<Vec<AppInfo>>> {
  let caller = Caller::load(&db, auth.user_id).await?;
  let apps = k8s::cached(&kube.stores()?.apps).await?;
  Ok(Json(
    apps
      .iter()
      .filter(|app| caller.can_access(&app.spec.access))
      .map(|app| AppInfo::from(&**app))
      .collect(),
  ))
}

/// Deploys the overview lists.
const RECENT_DEPLOYS: usize = 10;

#[derive(Serialize, JsonSchema, Debug, PartialEq)]
struct RecentDeploy {
  app: String,
  image: String,
  digest: Option<String>,
  /// RFC 3339 time of the deploy.
  at: String,
  reason: String,
}

/// The latest `limit` deploys of `apps`, newest first.
fn recent_deploys<'a>(apps: impl Iterator<Item = &'a App>, limit: usize) -> Vec<RecentDeploy> {
  let mut deploys: Vec<_> = apps
    .flat_map(|app| {
      let name = app.name_any();
      app
        .status
        .iter()
        .flat_map(|s| s.history.iter())
        .map(move |d| RecentDeploy {
          app: name.clone(),
          image: d.image.clone(),
          digest: d.digest.clone(),
          at: d.at.clone(),
          reason: d.reason.clone(),
        })
    })
    .collect();
  // RFC 3339 times in UTC sort as text
  deploys.sort_by(|a, b| b.at.cmp(&a.at));
  deploys.truncate(limit);
  deploys
}

async fn list_recent_deploys(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
) -> Result<Json<Vec<RecentDeploy>>> {
  let caller = Caller::load(&db, auth.user_id).await?;
  let apps = k8s::cached(&kube.stores()?.apps).await?;
  Ok(Json(recent_deploys(
    apps
      .iter()
      .filter(|app| caller.can_access(&app.spec.access))
      .map(|app| &**app),
    RECENT_DEPLOYS,
  )))
}

async fn get_app(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<Json<AppDetails>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  Ok(Json(app.into()))
}

/// A DNS label, the format of app names.
/// Names of the static routes next to `/{name}`, an app with one would be unreachable.
const RESERVED: [&str; 5] = [
  "deploys",
  "principals",
  "providers",
  "pull-secrets",
  "storage-classes",
];

pub fn valid_name(name: &str) -> bool {
  !RESERVED.contains(&name)
    && !name.is_empty()
    && name.len() <= 63
    && name
      .chars()
      .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    && !name.starts_with('-')
    && !name.ends_with('-')
}

#[derive(Deserialize, JsonSchema)]
struct CreateApp {
  name: String,
  spec: AppSpec,
  /// Secret values, only ever written.
  #[serde(default)]
  secrets: BTreeMap<String, String>,
}

#[derive(Serialize, JsonSchema)]
struct Created {
  name: String,
}

/// An app may only use the registry image of its own name, its pull login covers no other.
fn check_image(registry: &RegistryState, name: &str, image: &str) -> Result<()> {
  if let Some(registry) = &registry.0
    && foreign_image(image, registry.host(), name)
  {
    bail!(
      BAD_REQUEST,
      format!(
        "the app {name} can only use the registry image {}/{name}",
        registry.host()
      )
    );
  }
  Ok(())
}

async fn create_app(
  auth: JwtAuth<AppCreate>,
  db: Connection,
  kube: Kube,
  registry: RegistryState,
  Json(req): Json<CreateApp>,
) -> Result<Json<Created>> {
  if !valid_name(&req.name) {
    bail!(
      BAD_REQUEST,
      "the name must be a lowercase DNS label and not principals, providers, pull-secrets or storage-classes"
    );
  }
  check_image(&registry, &req.name, &req.spec.image)?;
  check_secret_keys(req.secrets.keys())?;
  let client = kube.client()?;
  let caller = Caller::load(&db, auth.user_id).await?;
  // a name pushed before its app exists belongs to the pusher, admins may take it over
  let reserved = match &registry.0 {
    Some(_) => db
      .registry()
      .repository(&req.name)
      .await?
      .and_then(|r| r.owner),
    None => None,
  };
  if reserved.is_some_and(|owner| owner != caller.user && !caller.admin) {
    bail!(CONFLICT, "the name is reserved by another user");
  }

  let mut spec = req.spec;
  if !spec.access.users.contains(&caller.user) {
    spec.access.users.push(caller.user);
  }
  let mut app = App::new(&req.name, spec);
  app.metadata.namespace = Some(kube.namespace.clone());
  let api: Api<App> = kube.api()?;
  let app = api
    .create(&PostParams::default(), &app)
    .await
    .map_err(kube_error)?;
  if !req.secrets.is_empty() {
    if let Err(e) = secrets::write(client, &app, &values_secret(&app), req.secrets).await {
      // no app without its secrets; the reservation stays for the next try
      if let Err(delete) = api.delete(&req.name, &DeleteParams::default()).await {
        warn!(
          "Failed to remove app {} after its secrets failed: {delete}",
          req.name
        );
      }
      return Err(e);
    }
    // the values secret is optional in the pods, ones started before it existed restart
    let path = AppPath {
      name: req.name.clone(),
    };
    annotate(&kube, &path, RESTART_ANNOTATION).await?;
  }
  if reserved.is_some() {
    db.registry().clear_owner(&req.name).await?;
  }
  Ok(Json(Created { name: req.name }))
}

#[derive(Deserialize, JsonSchema)]
struct UpdateApp {
  spec: AppSpec,
}

async fn update_app(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  registry: RegistryState,
  Path(path): Path<AppPath>,
  Json(req): Json<UpdateApp>,
) -> Result<Json<AppDetails>> {
  let (_, caller) = load(&kube, &db, auth.user_id, &path).await?;
  check_image(&registry, &path.name, &req.spec.image)?;
  let api: Api<App> = kube.api()?;
  // not the cache: its resource version may be behind
  let mut app = api.get(&path.name).await.map_err(kube_error)?;
  let mut spec = req.spec;
  caller.keep_self(&mut spec.access);
  app.spec = spec;
  // the resource version of the read makes concurrent edits fail instead of overwrite
  let app = api
    .replace(&path.name, &PostParams::default(), &app)
    .await
    .map_err(kube_error)?;
  Ok(Json(app.into()))
}

async fn delete_app(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  registry: RegistryState,
  Path(path): Path<AppPath>,
) -> Result<()> {
  load(&kube, &db, auth.user_id, &path).await?;
  let api: Api<App> = kube.api()?;
  api
    .delete(&path.name, &DeleteParams::default())
    .await
    .map_err(kube_error)?;
  // the operator triggers it too, but only for apps it already put its finalizer on
  if let Some(registry) = registry.0 {
    registry.trigger_cleanup();
  }
  Ok(())
}

#[derive(Serialize, JsonSchema)]
struct SecretKeys {
  keys: Vec<String>,
}

async fn get_secrets(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<Json<SecretKeys>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  let values = secrets::read(kube.client()?, &app, &values_secret(&app)).await?;
  Ok(Json(SecretKeys {
    keys: values.into_keys().collect(),
  }))
}

#[derive(Deserialize, JsonSchema)]
struct SetSecrets {
  /// All keys of the secret. `null` keeps the current value, missing keys are removed.
  values: BTreeMap<String, Option<String>>,
}

fn check_secret_keys<'a>(mut keys: impl Iterator<Item = &'a String>) -> Result<()> {
  if let Some(key) = keys.find(|key| !secrets::valid_key(key)) {
    bail!(
      BAD_REQUEST,
      format!("secret key {key:?} may only contain letters, digits, '-', '_' and '.'")
    );
  }
  Ok(())
}

/// New contents of the values secret.
pub fn merge_secrets(
  current: BTreeMap<String, String>,
  values: BTreeMap<String, Option<String>>,
) -> Result<BTreeMap<String, String>> {
  let mut next = BTreeMap::new();
  for (key, value) in values {
    let value = match value {
      Some(value) => value,
      None => match current.get(&key) {
        Some(value) => value.clone(),
        None => {
          bail!(BAD_REQUEST, format!("secret {key} has no value"));
        }
      },
    };
    next.insert(key, value);
  }
  Ok(next)
}

async fn set_secrets(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
  Json(req): Json<SetSecrets>,
) -> Result<()> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  check_secret_keys(req.values.keys())?;
  let client = kube.client()?;
  let name = values_secret(&app);
  let changed = secrets::update(client, &app, &name, |current| {
    let next = merge_secrets(current.clone(), req.values.clone())?;
    Ok((next != current).then_some(next))
  })
  .await?;
  if changed {
    // environment variables only change when the pods restart
    annotate(&kube, &path, RESTART_ANNOTATION).await?;
  }
  Ok(())
}

async fn annotate(kube: &Kube, path: &AppPath, annotation: &str) -> Result<()> {
  let api: Api<App> = kube.api()?;
  let patch = json!({ "metadata": { "annotations": { annotation: Utc::now().to_rfc3339() } } });
  api
    .patch(&path.name, &PatchParams::default(), &Patch::Merge(patch))
    .await
    .map_err(kube_error)?;
  Ok(())
}

async fn redeploy(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<()> {
  load(&kube, &db, auth.user_id, &path).await?;
  annotate(&kube, &path, REDEPLOY_ANNOTATION).await
}

#[derive(Serialize, JsonSchema)]
struct PodInfo {
  name: String,
  phase: String,
  ready: bool,
  restarts: i32,
  created: Option<String>,
}

async fn list_pods(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<Json<Vec<PodInfo>>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  let api: Api<Pod> = kube.api()?;
  let params = ListParams::default().labels(&format!("{APP_LABEL}={}", app.name_any()));
  let pods = api.list(&params).await.map_err(kube_error)?;
  Ok(Json(
    pods
      .iter()
      .map(|pod| {
        let status = pod.status.clone().unwrap_or_default();
        let containers = status.container_statuses.unwrap_or_default();
        PodInfo {
          name: pod.name_any(),
          phase: status.phase.unwrap_or_default(),
          ready: !containers.is_empty() && containers.iter().all(|c| c.ready),
          restarts: containers.iter().map(|c| c.restart_count).sum(),
          created: pod.creation_timestamp().map(|t| t.0.to_string()),
        }
      })
      .collect(),
  ))
}

#[derive(Serialize, JsonSchema)]
struct EventInfo {
  #[serde(rename = "type")]
  type_: String,
  reason: String,
  message: String,
  object: String,
  count: i32,
  last: Option<String>,
}

/// Objects of the app are named like the app or prefixed with it. An object that also matches an
/// app with a longer name, `web-api-x` of `web-api` next to `web`, belongs to that app.
// shortcut: an object of `web` named like another app, a volume `api` next to the app `web-api`,
// goes to the other app. Follow owner references to upgrade, that needs read access to more kinds.
pub fn belongs_to(app: &str, apps: &[String], object: &str) -> bool {
  let named = |app: &str| object == app || object.starts_with(&format!("{app}-"));
  named(app)
    && !apps
      .iter()
      .any(|other| other.len() > app.len() && named(other))
}

async fn list_events(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<Json<Vec<EventInfo>>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  let api: Api<Event> = kube.api()?;
  let events = api.list(&ListParams::default()).await.map_err(kube_error)?;
  let apps: Vec<String> = kube
    .api::<App>()?
    .list_metadata(&ListParams::default())
    .await
    .map_err(kube_error)?
    .iter()
    .map(ResourceExt::name_any)
    .collect();
  let name = app.name_any();
  let mut events: Vec<EventInfo> = events
    .iter()
    .filter(|e| {
      belongs_to(
        &name,
        &apps,
        e.involved_object.name.as_deref().unwrap_or_default(),
      )
    })
    .map(|e| EventInfo {
      type_: e.type_.clone().unwrap_or_default(),
      reason: e.reason.clone().unwrap_or_default(),
      message: e.message.clone().unwrap_or_default(),
      object: format!(
        "{}/{}",
        e.involved_object.kind.clone().unwrap_or_default(),
        e.involved_object.name.clone().unwrap_or_default()
      ),
      count: e.count.unwrap_or(1),
      last: e
        .last_timestamp
        .as_ref()
        .map(|t| t.0.to_string())
        .or_else(|| e.event_time.as_ref().map(|t| t.0.to_string())),
    })
    .collect();
  events.sort_by(|a, b| b.last.cmp(&a.last));
  Ok(Json(events))
}

#[derive(Serialize, JsonSchema)]
struct Webhook {
  url: String,
  token: String,
}

async fn webhook_info(kube: &Kube, app: &App, config: &Config) -> Result<Webhook> {
  let values = secrets::read(kube.client()?, app, &webhook_secret(app)).await?;
  let Some(token) = values.get(secrets::WEBHOOK_KEY) else {
    bail!(SERVICE_UNAVAILABLE, "the webhook is not ready yet");
  };
  let url = config
    .site
    .site_url
    .join(&format!("api/webhook/{}", app.name_any()))?;
  Ok(Webhook {
    url: url.to_string(),
    token: token.clone(),
  })
}

async fn get_webhook(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  config: Config,
  Path(path): Path<AppPath>,
) -> Result<Json<Webhook>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  Ok(Json(webhook_info(&kube, &app, &config).await?))
}

async fn regenerate_webhook(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  config: Config,
  Path(path): Path<AppPath>,
) -> Result<Json<Webhook>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  let values = BTreeMap::from([(secrets::WEBHOOK_KEY.to_string(), secrets::random(40))]);
  secrets::write(kube.client()?, &app, &webhook_secret(&app), values).await?;
  Ok(Json(webhook_info(&kube, &app, &config).await?))
}

#[derive(Serialize, JsonSchema)]
struct Principal {
  uuid: Uuid,
  name: String,
}

#[derive(Serialize, JsonSchema)]
struct Principals {
  users: Vec<Principal>,
  groups: Vec<Principal>,
}

/// Users and groups that apps can be shared with.
async fn list_principals(_auth: JwtAuth<AppCreate>, db: Connection) -> Result<Json<Principals>> {
  let users = db.user().list_users_simple().await?;
  let groups = db.group().list_groups_simple().await?;
  Ok(Json(Principals {
    users: users
      .into_iter()
      .map(|u| Principal {
        uuid: u.id,
        name: u.name,
      })
      .collect(),
    groups: groups
      .into_iter()
      .map(|g| Principal {
        uuid: g.uuid,
        name: g.name,
      })
      .collect(),
  }))
}

#[derive(Serialize, JsonSchema)]
struct ProviderInfo {
  kind: String,
  name: String,
  variant: String,
  default: bool,
  /// Apps may choose per host whether traffic is proxied.
  proxy: bool,
  /// The proxy setting of hosts that choose none, if apps may choose one.
  proxied: Option<bool>,
  ready: bool,
  reason: String,
  message: String,
}

async fn providers_of<P: ProviderKind>(
  store: &Store<P>,
  out: &mut Vec<ProviderInfo>,
) -> Result<()> {
  for p in k8s::cached(store).await? {
    let status = p.status().cloned().unwrap_or_default();
    let ready = status.conditions.iter().find(|c| c.type_ == "Ready");
    out.push(ProviderInfo {
      kind: P::kind(&()).to_string(),
      name: p.name_any(),
      variant: p.variant().into(),
      default: p.is_default(),
      proxy: p.proxy(),
      proxied: p.proxied(),
      ready: ready.is_some_and(|c| c.status == "True"),
      reason: ready.map_or_else(|| "Pending".into(), |c| c.reason.clone()),
      message: ready.map(|c| c.message.clone()).unwrap_or_default(),
    });
  }
  Ok(())
}

/// Every provider of the cluster. Apps pick from them by name.
async fn list_providers(
  _auth: JwtAuth<ProviderView>,
  kube: Kube,
) -> Result<Json<Vec<ProviderInfo>>> {
  let s = kube.stores()?;
  let mut out = Vec::new();
  providers_of(&s.ingress, &mut out).await?;
  providers_of(&s.cert, &mut out).await?;
  providers_of(&s.dns, &mut out).await?;
  providers_of(&s.database, &mut out).await?;
  providers_of(&s.storage, &mut out).await?;
  providers_of(&s.secret, &mut out).await?;
  providers_of(&s.oidc, &mut out).await?;
  providers_of(&s.network, &mut out).await?;
  Ok(Json(out))
}

#[derive(Serialize, JsonSchema)]
struct StorageClassInfo {
  name: String,
  /// Volumes without a storage class use this one.
  default: bool,
}

/// Storage classes of the cluster, volumes pick one by name.
async fn list_storage_classes(_auth: JwtAuth, kube: Kube) -> Result<Json<Vec<StorageClassInfo>>> {
  let api: Api<StorageClass> = Api::all(kube.client()?.clone());
  let list = api.list(&ListParams::default()).await.map_err(kube_error)?;
  Ok(Json(
    list
      .into_iter()
      .map(|c| StorageClassInfo {
        default: c
          .annotations()
          .get("storageclass.kubernetes.io/is-default-class")
          .is_some_and(|v| v == "true"),
        name: c.name_any(),
      })
      .collect(),
  ))
}

/// Names of the registry login secrets in the apps namespace, apps pull images with them.
async fn list_pull_secrets(_auth: JwtAuth, kube: Kube) -> Result<Json<Vec<String>>> {
  let api: Api<Secret> = kube.api()?;
  let params = ListParams::default().fields("type=kubernetes.io/dockerconfigjson");
  let list = api.list_metadata(&params).await.map_err(kube_error)?;
  Ok(Json(
    list
      .into_iter()
      // the registry logins Kuiper makes for apps are added by itself
      .filter(|s| !s.labels().contains_key(k8s::render::APP_LABEL))
      .map(|s| s.name_any())
      .collect(),
  ))
}

#[derive(Deserialize)]
struct LogQuery {
  pod: Option<String>,
  /// The log of the container before the last restart, e.g. the run that crashed.
  #[serde(default)]
  previous: bool,
}

/// Follows the running container, the log of a previous one is complete.
fn log_params(previous: bool) -> LogParams {
  LogParams {
    container: Some("app".into()),
    follow: !previous,
    previous,
    tail_lines: Some(500),
    ..Default::default()
  }
}

/// Streams the logs of a pod of the app as text messages, the newest pod if none is given.
async fn logs(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
  Query(query): Query<LogQuery>,
  ws: WebSocketUpgrade,
) -> Result<Response> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  let api: Api<Pod> = kube.api()?;
  let params = ListParams::default().labels(&format!("{APP_LABEL}={}", app.name_any()));
  let mut pods = api.list(&params).await.map_err(kube_error)?.items;
  pods.sort_by_key(|p| std::cmp::Reverse(p.creation_timestamp()));
  let pod = match query.pod {
    Some(pod) if pods.iter().any(|p| p.name_any() == pod) => pod,
    Some(_) => {
      bail!(NOT_FOUND, "pod not found");
    }
    None => match pods.first() {
      Some(pod) => pod.name_any(),
      None => {
        bail!(NOT_FOUND, "the app has no pods");
      }
    },
  };

  Ok(ws.on_upgrade(move |mut socket| async move {
    let params = log_params(query.previous);
    let stream = match api.log_stream(&pod, &params).await {
      Ok(stream) => stream,
      Err(e) => {
        let _ = socket
          .send(Message::Text(format!("failed to read logs: {e}").into()))
          .await;
        return;
      }
    };
    let mut lines = stream.lines();
    loop {
      tokio::select! {
        line = lines.next() => match line {
          Some(Ok(line)) => {
            if socket.send(Message::Text(line.into())).await.is_err() {
              break;
            }
          }
          Some(Err(e)) => {
            warn!("Log stream of {pod} failed: {e}");
            break;
          }
          None => break,
        },
        msg = socket.recv() => {
          if !matches!(msg, Some(Ok(_))) {
            break;
          }
        }
      }
    }
  }))
}

pub async fn state(
  router: ApiRouter,
  config: &Config,
  updater: Updater,
  registry: Option<crate::registry::Registry>,
) -> (ApiRouter, Kube) {
  let client = if config.k8s_disabled() {
    None
  } else {
    Some(
      k8s::client()
        .await
        .expect("Failed to create the Kubernetes client"),
    )
  };
  let stores = client.clone().map(|client| {
    k8s::spawn(
      client,
      updater,
      config.insecure_registries(),
      config.apps_namespace.clone(),
      registry,
    )
  });
  let kube = Kube {
    client,
    namespace: config.apps_namespace.clone(),
    stores,
  };
  (router.layer(Extension(kube.clone())), kube)
}

#[cfg(test)]
mod test {
  use super::*;

  #[test]
  fn names_are_dns_labels() {
    assert!(valid_name("my-app1"));
    assert!(!valid_name(""));
    assert!(!valid_name("-a"));
    assert!(!valid_name("a-"));
    assert!(!valid_name("My"));
    assert!(!valid_name("a.b"));
    assert!(!valid_name(&"a".repeat(64)));
    assert!(!valid_name("providers"));
  }

  #[test]
  fn secrets_merge_keeps_null_values_and_drops_missing() {
    let current = BTreeMap::from([
      ("A".to_string(), "1".to_string()),
      ("B".to_string(), "2".to_string()),
    ]);
    let next = merge_secrets(
      current.clone(),
      BTreeMap::from([
        ("A".to_string(), None),
        ("C".to_string(), Some("3".to_string())),
      ]),
    )
    .unwrap();
    assert_eq!(next.len(), 2);
    assert_eq!(next["A"], "1");
    assert_eq!(next["C"], "3");
    assert!(merge_secrets(current, BTreeMap::from([("D".to_string(), None)])).is_err());
  }

  fn app_with_history(name: &str, history: &[(&str, &str)]) -> App {
    serde_json::from_value(json!({
      "apiVersion": "kuiper.profidev.io/v1alpha1",
      "kind": "App",
      "metadata": { "name": name },
      "spec": { "image": "web:1" },
      "status": {
        "history": history.iter().map(|(at, reason)| json!({
          "image": "web:1", "at": at, "reason": reason
        })).collect::<Vec<_>>()
      }
    }))
    .unwrap()
  }

  #[test]
  fn recent_deploys_are_newest_first_and_limited() {
    let a = app_with_history(
      "a",
      &[
        ("2026-12-23T10:00:00+00:00", "Redeploy"),
        ("2026-12-20T10:00:00+00:00", "Created"),
      ],
    );
    let b = app_with_history("b", &[("2026-12-22T10:00:00+00:00", "Created")]);
    let mut c = app_with_history("c", &[]);
    c.status = None;

    let deploys = recent_deploys([&a, &b, &c].into_iter(), 2);
    let got: Vec<_> = deploys
      .iter()
      .map(|d| (d.app.as_str(), d.reason.as_str()))
      .collect();
    assert_eq!(got, [("a", "Redeploy"), ("b", "Created")]);
    assert_eq!(recent_deploys([&a, &b, &c].into_iter(), 10).len(), 3);
  }

  #[test]
  fn deploys_route_is_no_app_name() {
    assert!(!valid_name("deploys"));
  }

  #[test]
  fn previous_logs_do_not_follow() {
    assert!(log_params(false).follow);
    let previous = log_params(true);
    assert!(previous.previous && !previous.follow);
  }

  #[test]
  fn events_belong_by_name_prefix() {
    let apps = ["web".to_string(), "web-api".to_string()];
    assert!(belongs_to("web", &apps, "web"));
    assert!(belongs_to("web", &apps, "web-6d9f-abc"));
    assert!(!belongs_to("web", &apps, "webapp"));
    // the objects of the longer name go to that app
    assert!(!belongs_to("web", &apps, "web-api"));
    assert!(!belongs_to("web", &apps, "web-api-6d9f-abc"));
    assert!(belongs_to("web-api", &apps, "web-api-6d9f-abc"));
  }
}
