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
  backend::auth::jwt_auth::JwtAuth,
  bail,
  db::{init::Connection, tables::ConnectionExt},
  error::{ErrorReport, Result},
  eyre,
};
use chrono::Utc;
use futures_util::{AsyncBufReadExt, StreamExt};
use http::StatusCode;
use k8s_openapi::api::core::v1::{Event, Namespace, Pod};
use kube::{
  Api, Client, ResourceExt,
  api::{DeleteParams, ListParams, LogParams, ObjectMeta, Patch, PatchParams, PostParams},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing::warn;
use uuid::Uuid;

use crate::{
  config::Config,
  k8s::{
    self, OWNER_LABEL, ProviderKind, REDEPLOY_ANNOTATION,
    crd::{
      App, AppSpec, AppStatus, CertProvider, DatabaseProvider, DnsProvider, IngressProvider,
      NetworkPolicyProvider, OidcProvider, SecretProvider, StorageProvider,
    },
    render::{APP_LABEL, RESTART_ANNOTATION, values_secret, webhook_secret},
    secrets,
  },
};
use access::{AppAdmin, AppCreate, Caller, ProviderView};

pub mod access;
mod webhook;

pub fn router() -> ApiRouter {
  ApiRouter::new()
    .api_route("/", get_with(list_apps, |op| op.id("listApps")))
    .api_route("/", post_with(create_app, |op| op.id("createApp")))
    .api_route(
      "/namespaces",
      get_with(list_namespaces, |op| op.id("listNamespaces")),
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
      "/{namespace}/{name}",
      get_with(get_app, |op| op.id("getApp")),
    )
    .api_route(
      "/{namespace}/{name}",
      put_with(update_app, |op| op.id("updateApp")),
    )
    .api_route(
      "/{namespace}/{name}",
      delete_with(delete_app, |op| op.id("deleteApp")),
    )
    .api_route(
      "/{namespace}/{name}/secrets",
      get_with(get_secrets, |op| op.id("getAppSecrets")),
    )
    .api_route(
      "/{namespace}/{name}/secrets",
      put_with(set_secrets, |op| op.id("setAppSecrets")),
    )
    .api_route(
      "/{namespace}/{name}/pods",
      get_with(list_pods, |op| op.id("listAppPods")),
    )
    .api_route(
      "/{namespace}/{name}/events",
      get_with(list_events, |op| op.id("listAppEvents")),
    )
    .api_route(
      "/{namespace}/{name}/redeploy",
      post_with(redeploy, |op| op.id("redeployApp")),
    )
    .api_route(
      "/{namespace}/{name}/webhook",
      get_with(get_webhook, |op| op.id("getAppWebhook")),
    )
    .api_route(
      "/{namespace}/{name}/webhook",
      post_with(regenerate_webhook, |op| op.id("regenerateAppWebhook")),
    )
    .route("/{namespace}/{name}/logs", get(logs))
}

pub fn webhook_router() -> ApiRouter {
  webhook::router()
}

/// The Kubernetes client, `None` if Kubernetes is disabled.
#[derive(Clone, FromRequestParts, OperationIo)]
#[from_request(via(Extension))]
pub struct Kube(pub Option<Client>);

impl Kube {
  pub fn client(&self) -> Result<&Client> {
    match &self.0 {
      Some(client) => Ok(client),
      None => {
        bail!(SERVICE_UNAVAILABLE, "Kubernetes is not enabled");
      }
    }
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
  namespace: String,
  name: String,
}

#[derive(Serialize, JsonSchema)]
struct AppInfo {
  namespace: String,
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
      namespace: app.namespace().unwrap_or_default(),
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
  namespace: String,
  name: String,
  uid: String,
  spec: AppSpec,
  status: AppStatus,
  /// Kuiper created the namespace and deletes it with the app.
  managed_namespace: bool,
}

async fn apps_api(kube: &Kube, namespace: &str) -> Result<Api<App>> {
  Ok(Api::namespaced(kube.client()?.clone(), namespace))
}

/// The app if the caller may access it.
async fn load(kube: &Kube, db: &Connection, user: Uuid, path: &AppPath) -> Result<(App, Caller)> {
  let caller = Caller::load(db, user).await?;
  let api = apps_api(kube, &path.namespace).await?;
  let Some(app) = api.get_opt(&path.name).await.map_err(kube_error)? else {
    bail!(NOT_FOUND, "app not found");
  };
  caller.check(&app)?;
  Ok((app, caller))
}

async fn list_apps(auth: JwtAuth, db: Connection, kube: Kube) -> Result<Json<Vec<AppInfo>>> {
  let caller = Caller::load(&db, auth.user_id).await?;
  let api: Api<App> = Api::all(kube.client()?.clone());
  let apps = api.list(&ListParams::default()).await.map_err(kube_error)?;
  Ok(Json(
    apps
      .iter()
      .filter(|app| caller.can_access(&app.spec.access))
      .map(AppInfo::from)
      .collect(),
  ))
}

async fn get_app(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<Json<AppDetails>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  Ok(Json(details(&kube, app).await?))
}

async fn details(kube: &Kube, app: App) -> Result<AppDetails> {
  let namespace = app.namespace().unwrap_or_default();
  let namespaces: Api<Namespace> = Api::all(kube.client()?.clone());
  let ns = namespaces.get_opt(&namespace).await.map_err(kube_error)?;
  let managed_namespace =
    ns.is_some_and(|ns| ns.labels().get(OWNER_LABEL) == Some(&app.name_any()));
  Ok(AppDetails {
    namespace,
    name: app.name_any(),
    uid: app.uid().unwrap_or_default(),
    status: app.status.clone().unwrap_or_default(),
    spec: app.spec,
    managed_namespace,
  })
}

/// A DNS label, the format of namespace and app names.
pub fn valid_name(name: &str) -> bool {
  !name.is_empty()
    && name.len() <= 63
    && name
      .chars()
      .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    && !name.starts_with('-')
    && !name.ends_with('-')
}

#[derive(Deserialize, JsonSchema)]
struct CreateApp {
  namespace: String,
  name: String,
  /// Create the namespace for the app; it is deleted with the app.
  #[serde(default)]
  create_namespace: bool,
  spec: AppSpec,
  /// Secret values, only ever written.
  #[serde(default)]
  secrets: BTreeMap<String, String>,
}

#[derive(Serialize, JsonSchema)]
struct Created {
  namespace: String,
  name: String,
}

async fn create_app(
  auth: JwtAuth<AppCreate>,
  db: Connection,
  kube: Kube,
  Json(req): Json<CreateApp>,
) -> Result<Json<Created>> {
  if !valid_name(&req.namespace) || !valid_name(&req.name) {
    bail!(BAD_REQUEST, "names must be lowercase DNS labels");
  }
  let client = kube.client()?;
  let caller = Caller::load(&db, auth.user_id).await?;
  let namespaces: Api<Namespace> = Api::all(client.clone());
  let existing = namespaces
    .get_opt(&req.namespace)
    .await
    .map_err(kube_error)?;

  match (&existing, req.create_namespace) {
    (Some(_), true) => {
      bail!(CONFLICT, "namespace already exists");
    }
    (None, false) => {
      bail!(BAD_REQUEST, "namespace does not exist");
    }
    (Some(ns), false) if !caller.admin => {
      // other users only use namespaces of apps they can access
      let owner = ns.labels().get(OWNER_LABEL).cloned();
      let api: Api<App> = Api::namespaced(client.clone(), &req.namespace);
      let allowed = match owner {
        Some(owner) => api
          .get_opt(&owner)
          .await
          .map_err(kube_error)?
          .is_some_and(|app| caller.can_access(&app.spec.access)),
        None => false,
      };
      if !allowed {
        bail!(FORBIDDEN, "only admins can use this namespace");
      }
    }
    _ => {}
  }

  if req.create_namespace {
    let ns = Namespace {
      metadata: ObjectMeta {
        name: Some(req.namespace.clone()),
        labels: Some(BTreeMap::from([(
          OWNER_LABEL.to_string(),
          req.name.clone(),
        )])),
        ..Default::default()
      },
      ..Default::default()
    };
    namespaces
      .create(&PostParams::default(), &ns)
      .await
      .map_err(kube_error)?;
  }

  let mut spec = req.spec;
  if !spec.access.users.contains(&caller.user) {
    spec.access.users.push(caller.user);
  }
  let mut app = App::new(&req.name, spec);
  app.metadata.namespace = Some(req.namespace.clone());
  let api = apps_api(&kube, &req.namespace).await?;
  let app = api
    .create(&PostParams::default(), &app)
    .await
    .map_err(kube_error)?;
  if !req.secrets.is_empty() {
    secrets::write(client, &app, &values_secret(&app), req.secrets).await?;
  }
  Ok(Json(Created {
    namespace: req.namespace,
    name: req.name,
  }))
}

#[derive(Deserialize, JsonSchema)]
struct UpdateApp {
  spec: AppSpec,
}

async fn update_app(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
  Json(req): Json<UpdateApp>,
) -> Result<Json<AppDetails>> {
  let (mut app, caller) = load(&kube, &db, auth.user_id, &path).await?;
  let mut spec = req.spec;
  caller.keep_self(&mut spec.access);
  app.spec = spec;
  let api = apps_api(&kube, &path.namespace).await?;
  // the resource version of the read makes concurrent edits fail instead of overwrite
  let app = api
    .replace(&path.name, &PostParams::default(), &app)
    .await
    .map_err(kube_error)?;
  Ok(Json(details(&kube, app).await?))
}

async fn delete_app(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<()> {
  load(&kube, &db, auth.user_id, &path).await?;
  let api = apps_api(&kube, &path.namespace).await?;
  api
    .delete(&path.name, &DeleteParams::default())
    .await
    .map_err(kube_error)?;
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
  let client = kube.client()?;
  let name = values_secret(&app);
  let current = secrets::read(client, &app, &name).await?;
  let next = merge_secrets(current.clone(), req.values)?;
  if next != current {
    secrets::write(client, &app, &name, next).await?;
    // environment variables only change when the pods restart
    annotate(&kube, &path, RESTART_ANNOTATION).await?;
  }
  Ok(())
}

async fn annotate(kube: &Kube, path: &AppPath, annotation: &str) -> Result<()> {
  let api = apps_api(kube, &path.namespace).await?;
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
  let api: Api<Pod> = Api::namespaced(kube.client()?.clone(), &path.namespace);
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

/// Objects of the app are named like the app or prefixed with it.
pub fn belongs_to(app: &str, object: &str) -> bool {
  object == app || object.starts_with(&format!("{app}-"))
}

async fn list_events(
  auth: JwtAuth,
  db: Connection,
  kube: Kube,
  Path(path): Path<AppPath>,
) -> Result<Json<Vec<EventInfo>>> {
  let (app, _) = load(&kube, &db, auth.user_id, &path).await?;
  let api: Api<Event> = Api::namespaced(kube.client()?.clone(), &path.namespace);
  let events = api.list(&ListParams::default()).await.map_err(kube_error)?;
  let name = app.name_any();
  let mut events: Vec<EventInfo> = events
    .iter()
    .filter(|e| belongs_to(&name, e.involved_object.name.as_deref().unwrap_or_default()))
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
  let url = config.site.site_url.join(&format!(
    "api/webhook/{}/{}",
    app.namespace().unwrap_or_default(),
    app.name_any()
  ))?;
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

async fn list_namespaces(_auth: JwtAuth<AppAdmin>, kube: Kube) -> Result<Json<Vec<String>>> {
  let api: Api<Namespace> = Api::all(kube.client()?.clone());
  let list = api
    .list_metadata(&ListParams::default())
    .await
    .map_err(kube_error)?;
  Ok(Json(list.iter().map(|ns| ns.name_any()).collect()))
}

#[derive(Serialize, JsonSchema)]
struct ProviderInfo {
  kind: String,
  name: String,
  variant: String,
  default: bool,
  ready: bool,
  reason: String,
  message: String,
}

async fn providers_of<P: ProviderKind>(client: &Client, out: &mut Vec<ProviderInfo>) -> Result<()> {
  let api: Api<P> = Api::all(client.clone());
  for p in api.list(&ListParams::default()).await.map_err(kube_error)? {
    let status = p.status().cloned().unwrap_or_default();
    let ready = status.conditions.iter().find(|c| c.type_ == "Ready");
    out.push(ProviderInfo {
      kind: P::kind(&()).to_string(),
      name: p.name_any(),
      variant: p.variant().into(),
      default: p.is_default(),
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
  let client = kube.client()?;
  let mut out = Vec::new();
  providers_of::<IngressProvider>(client, &mut out).await?;
  providers_of::<CertProvider>(client, &mut out).await?;
  providers_of::<DnsProvider>(client, &mut out).await?;
  providers_of::<DatabaseProvider>(client, &mut out).await?;
  providers_of::<StorageProvider>(client, &mut out).await?;
  providers_of::<SecretProvider>(client, &mut out).await?;
  providers_of::<OidcProvider>(client, &mut out).await?;
  providers_of::<NetworkPolicyProvider>(client, &mut out).await?;
  Ok(Json(out))
}

#[derive(Deserialize)]
struct LogQuery {
  pod: Option<String>,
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
  let api: Api<Pod> = Api::namespaced(kube.client()?.clone(), &path.namespace);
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
    let params = LogParams {
      container: Some("app".into()),
      follow: true,
      tail_lines: Some(500),
      ..Default::default()
    };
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

pub async fn state(router: ApiRouter, config: &Config) -> ApiRouter {
  let client = if config.k8s_enabled {
    match k8s::client().await {
      Ok(client) => Some(client),
      Err(e) => {
        warn!("Kubernetes API disabled, failed to create client: {e}");
        None
      }
    }
  } else {
    None
  };
  router.layer(Extension(Kube(client)))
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

  #[test]
  fn events_belong_by_name_prefix() {
    assert!(belongs_to("web", "web"));
    assert!(belongs_to("web", "web-6d9f-abc"));
    assert!(!belongs_to("web", "webapp"));
  }
}
