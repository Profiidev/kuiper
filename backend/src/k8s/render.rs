//! Turns an app and the providers of the cluster into the objects that run it. Pure, so the
//! whole rendering is tested without a cluster.
use std::{
  collections::BTreeMap,
  hash::{DefaultHasher, Hash, Hasher},
};

use k8s_openapi::api::core::v1::{EnvFromSource, Volume, VolumeMount};
use kube::{ResourceExt, api::DynamicObject};
use serde_json::{Value, json};

use super::{
  crd::{
    App, CertProviderSpec, DatabaseProviderSpec, DnsProviderSpec, IngressProviderSpec,
    NetworkPolicyProviderSpec, OidcProviderSpec, SecretProviderSpec, StorageProviderSpec,
  },
  providers::{
    Check, Contribution, Integration, PlanError, PlanResult,
    cert::CertClaim,
    ingress::{IngressClaim, port_name},
    owned, pick,
    secret::SecretClaim,
    secret_env_from,
  },
};

pub const APP_LABEL: &str = "kuiper.profidev.io/app";
pub const RESTART_ANNOTATION: &str = "kuiper.profidev.io/restart-at";
const HASH_ANNOTATION: &str = "kuiper.profidev.io/config-hash";

/// All providers of the cluster by name.
#[derive(Default, Clone, Debug)]
pub struct Providers {
  pub ingress: Vec<(String, IngressProviderSpec)>,
  pub cert: Vec<(String, CertProviderSpec)>,
  pub dns: Vec<(String, DnsProviderSpec)>,
  pub database: Vec<(String, DatabaseProviderSpec)>,
  pub storage: Vec<(String, StorageProviderSpec)>,
  pub secret: Vec<(String, SecretProviderSpec)>,
  pub oidc: Vec<(String, OidcProviderSpec)>,
  pub network: Vec<(String, NetworkPolicyProviderSpec)>,
}

#[derive(Debug, Default)]
pub struct Plan {
  /// Objects in the namespace of the app.
  pub objects: Vec<DynamicObject>,
  /// Objects in other namespaces.
  pub foreign: Vec<DynamicObject>,
  pub checks: Vec<Check>,
  pub urls: Vec<String>,
}

pub fn values_secret(app: &App) -> String {
  format!("{}-values", app.name_any())
}

pub fn generated_secret(app: &App) -> String {
  format!("{}-generated", app.name_any())
}

pub fn webhook_secret(app: &App) -> String {
  format!("{}-webhook", app.name_any())
}

/// Renders everything of the app. `image` is the reference the Deployment uses.
pub fn plan(app: &App, providers: &Providers, image: &str) -> PlanResult<Plan> {
  let spec = &app.spec;
  let mut extra = Contribution::default();

  if let Some(claim) = &spec.database {
    let (_, provider) = pick(
      "database",
      &providers.database,
      claim.provider.as_deref(),
      |p| p.default,
    )?;
    extra.merge(provider.contribute(app, claim)?);
  }
  if let Some(claim) = &spec.storage {
    let (_, provider) = pick(
      "storage",
      &providers.storage,
      claim.provider.as_deref(),
      |p| p.default,
    )?;
    extra.merge(provider.contribute(app, claim)?);
  }
  if let Some(claim) = &spec.oidc {
    let (_, provider) = pick("OIDC", &providers.oidc, claim.provider.as_deref(), |p| {
      p.default
    })?;
    extra.merge(provider.contribute(app, claim)?);
  }
  if let Some(claim) = &spec.network {
    let (_, provider) = pick(
      "network policy",
      &providers.network,
      claim.provider.as_deref(),
      |p| p.default,
    )?;
    extra.merge(provider.contribute(app, claim)?);
  }
  for (index, secret) in spec.secrets.external.iter().enumerate() {
    let (_, provider) = pick(
      "secret",
      &providers.secret,
      secret.provider.as_deref(),
      |p| p.default,
    )?;
    let claim = SecretClaim {
      index,
      secret: secret.clone(),
    };
    extra.merge(provider.contribute(app, &claim)?);
  }

  let mut plan = Plan::default();
  hosts(app, providers, &mut extra, &mut plan)?;

  plan.objects.extend(base(app, image, &extra)?);
  plan.objects.extend(extra.objects);
  plan.foreign.extend(extra.foreign);
  plan.checks.extend(extra.checks);
  Ok(plan)
}

/// Picks an optional provider: an unnamed one that does not exist means the feature is off.
fn optional<'a, S>(
  category: &str,
  providers: &'a [(String, S)],
  name: Option<&str>,
  is_default: impl Fn(&S) -> bool,
) -> PlanResult<Option<(&'a str, &'a S)>> {
  match pick(category, providers, name, is_default) {
    Ok(found) => Ok(Some(found)),
    Err(PlanError::Pending(_)) if name.is_none() => Ok(None),
    Err(e) => Err(e),
  }
}

/// Ingress, certificate and DNS of every host.
fn hosts(
  app: &App,
  providers: &Providers,
  extra: &mut Contribution,
  plan: &mut Plan,
) -> PlanResult<()> {
  let spec = &app.spec;
  if spec.hosts.is_empty() {
    return Ok(());
  }
  let (_, ingress) = pick(
    "ingress",
    &providers.ingress,
    spec.ingress.as_deref(),
    |p| p.default,
  )?;

  // one certificate per provider covers all of its hosts
  let mut certs: BTreeMap<&str, (&CertProviderSpec, Vec<String>)> = BTreeMap::new();
  let mut host_certs = Vec::new();
  for host in &spec.hosts {
    let cert = optional("cert", &providers.cert, host.cert.as_deref(), |p| p.default)?;
    if let Some((name, provider)) = cert {
      certs
        .entry(name)
        .or_insert((provider, Vec::new()))
        .1
        .push(host.host.clone());
    }
    host_certs.push(cert.map(|(name, _)| name));
  }
  let mut cert_extras = BTreeMap::new();
  for (name, (provider, hosts)) in certs {
    let claim = CertClaim {
      provider: name.into(),
      hosts,
    };
    let mut out = provider.contribute(app, &claim)?;
    cert_extras.insert(name, std::mem::take(&mut out.ingress));
    extra.merge(out);
  }

  for (host, cert) in spec.hosts.iter().zip(host_certs) {
    let mut extras = extra.ingress.clone();
    if let Some(cert) = cert {
      extras.merge(cert_extras[cert].clone());
    }
    if let Some((_, dns)) = optional("DNS", &providers.dns, host.dns.as_deref(), |p| p.default)? {
      let mut out = dns.contribute(app, host)?;
      extras.merge(std::mem::take(&mut out.ingress));
      extra.merge(out);
    }
    let scheme = if extras.tls_secret.is_some() {
      "https"
    } else {
      "http"
    };
    plan.urls.push(format!("{scheme}://{}", host.host));
    let claim = IngressClaim {
      host: host.clone(),
      extras,
    };
    let out = ingress.contribute(app, &claim)?;
    extra.merge(out);
  }
  // the extras only apply to the Ingress objects rendered above
  extra.ingress = Default::default();
  Ok(())
}

/// Deployment, Service, ConfigMaps and volumes.
fn base(app: &App, image: &str, extra: &Contribution) -> PlanResult<Vec<DynamicObject>> {
  let spec = &app.spec;
  let name = app.name_any();
  let mut objects = Vec::new();

  let mut env_from: Vec<EnvFromSource> = Vec::new();
  if !spec.env.is_empty() {
    let config = format!("{name}-env");
    objects.push(owned(
      app,
      "v1",
      "ConfigMap",
      &config,
      json!({ "data": spec.env }),
    ));
    env_from.push(EnvFromSource {
      config_map_ref: Some(k8s_openapi::api::core::v1::ConfigMapEnvSource {
        name: config,
        optional: None,
      }),
      ..Default::default()
    });
  }
  env_from.push(secret_env_from(&values_secret(app), true));
  if !spec.secrets.generate.is_empty() {
    env_from.push(secret_env_from(&generated_secret(app), true));
  }
  env_from.extend(extra.env_from.clone());

  let mut volumes: Vec<Value> = Vec::new();
  let mut mounts: Vec<Value> = Vec::new();
  for volume in &spec.volumes {
    let claim = format!("{name}-{}", volume.name);
    let mut pvc = json!({
      "accessModes": [volume.access_mode],
      "resources": { "requests": { "storage": volume.size } },
    });
    if let Some(class) = &volume.storage_class {
      pvc["storageClassName"] = class.clone().into();
    }
    objects.push(owned(
      app,
      "v1",
      "PersistentVolumeClaim",
      &claim,
      json!({ "spec": pvc }),
    ));
    volumes.push(json!({ "name": volume.name, "persistentVolumeClaim": { "claimName": claim } }));
    mounts.push(json!({ "name": volume.name, "mountPath": volume.mount_path }));
  }

  if !spec.files.is_empty() {
    let config = format!("{name}-files");
    let data: BTreeMap<String, &str> = spec
      .files
      .iter()
      .enumerate()
      .map(|(i, f)| (format!("file-{i}"), f.content.as_str()))
      .collect();
    objects.push(owned(
      app,
      "v1",
      "ConfigMap",
      &config,
      json!({ "data": data }),
    ));
    volumes.push(json!({ "name": "kuiper-files", "configMap": { "name": config } }));
    for (i, file) in spec.files.iter().enumerate() {
      mounts.push(json!({ "name": "kuiper-files", "mountPath": file.path, "subPath": format!("file-{i}"), "readOnly": true }));
    }
  }

  if !spec.secrets.files.is_empty() {
    let items: Vec<Value> = spec
      .secrets
      .files
      .iter()
      .enumerate()
      .map(|(i, f)| json!({ "key": f.key, "path": format!("file-{i}") }))
      .collect();
    let mut sources =
      vec![json!({ "secret": { "name": values_secret(app), "items": items, "optional": true } })];
    if !spec.secrets.generate.is_empty() {
      // a key only exists in one of both secrets
      let generated: Vec<&Value> = items
        .iter()
        .filter(|i| spec.secrets.generate.iter().any(|g| i["key"] == g.key))
        .collect();
      if !generated.is_empty() {
        sources[0]["secret"]["items"] = items
          .iter()
          .filter(|i| !generated.contains(i))
          .cloned()
          .collect();
        sources.push(json!({ "secret": { "name": generated_secret(app), "items": generated, "optional": true } }));
      }
    }
    volumes.push(json!({ "name": "kuiper-secret-files", "projected": { "sources": sources } }));
    for (i, file) in spec.secrets.files.iter().enumerate() {
      mounts.push(json!({ "name": "kuiper-secret-files", "mountPath": file.path, "subPath": format!("file-{i}"), "readOnly": true }));
    }
  }

  volumes.extend(extra.volumes.iter().map(to_value::<Volume>));
  mounts.extend(extra.volume_mounts.iter().map(to_value::<VolumeMount>));

  let mut container = json!({
    "name": "app",
    "image": image,
    "imagePullPolicy": if image.contains('@') { "IfNotPresent" } else { "Always" },
    "env": extra.env,
    "envFrom": env_from,
    "ports": spec.ports.iter().map(|p| json!({ "name": p.name, "containerPort": p.port })).collect::<Vec<_>>(),
    "volumeMounts": mounts,
  });
  if let Some(command) = &spec.command {
    container["command"] = json!(command);
  }
  if let Some(args) = &spec.args {
    container["args"] = json!(args);
  }
  if let Some(resources) = &spec.resources {
    container["resources"] = json!(resources);
  }
  for (field, probe) in [
    ("livenessProbe", &spec.probes.liveness),
    ("readinessProbe", &spec.probes.readiness),
  ] {
    if let Some(probe) = probe {
      container[field] = json!({ "httpGet": {
        "path": probe.path, "port": port_name(app, probe.port.as_deref())?,
      }});
    }
  }

  let mut annotations = BTreeMap::from([(HASH_ANNOTATION.to_string(), config_hash(app))]);
  if let Some(restart) = app.annotations().get(RESTART_ANNOTATION) {
    annotations.insert(RESTART_ANNOTATION.into(), restart.clone());
  }
  let labels = json!({ APP_LABEL: name });
  // two pods can not mount the same single-node volume during a rolling update
  let strategy = if spec
    .volumes
    .iter()
    .any(|v| v.access_mode == "ReadWriteOnce")
  {
    "Recreate"
  } else {
    "RollingUpdate"
  };
  objects.push(owned(
    app,
    "apps/v1",
    "Deployment",
    &name,
    json!({ "spec": {
      "replicas": spec.replicas,
      "selector": { "matchLabels": labels },
      "strategy": { "type": strategy },
      "template": {
        "metadata": { "labels": labels, "annotations": annotations },
        "spec": {
          "containers": [container],
          "volumes": volumes,
          "imagePullSecrets": spec.image_pull_secrets.iter().map(|s| json!({ "name": s })).collect::<Vec<_>>(),
        },
      },
    }}),
  ));

  if !spec.ports.is_empty() {
    objects.push(owned(
      app,
      "v1",
      "Service",
      &name,
      json!({ "spec": {
        "selector": labels,
        "ports": spec.ports.iter().map(|p| json!({ "name": p.name, "port": p.port, "targetPort": p.name })).collect::<Vec<_>>(),
      }}),
    ));
  }
  Ok(objects)
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
  serde_json::to_value(value).expect("serializable")
}

/// Changes when the config of the pod changes, so the pods restart.
fn config_hash(app: &App) -> String {
  let mut hasher = DefaultHasher::new();
  serde_json::to_string(&(&app.spec.env, &app.spec.files))
    .expect("serializable")
    .hash(&mut hasher);
  format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod test {
  use super::*;
  use crate::k8s::{
    crd::{CertManager, DbOperator, ExistingSecret, ExternalDns, ExternalSecrets, Traefik},
    providers::test::{app, find},
  };

  fn providers() -> Providers {
    Providers {
      ingress: vec![(
        "traefik".into(),
        IngressProviderSpec {
          default: true,
          traefik: Some(Traefik::default()),
        },
      )],
      cert: vec![
        (
          "letsencrypt".into(),
          CertProviderSpec {
            default: true,
            cert_manager: Some(CertManager {
              issuer: "prod".into(),
              issuer_kind: "ClusterIssuer".into(),
            }),
            ..Default::default()
          },
        ),
        (
          "cloudflare".into(),
          CertProviderSpec {
            existing_secret: Some(ExistingSecret {
              secret_name: "cf".into(),
              client_auth_ca_secret: None,
            }),
            ..Default::default()
          },
        ),
      ],
      dns: vec![(
        "cloudflare".into(),
        DnsProviderSpec {
          default: true,
          external_dns: Some(ExternalDns {
            target: Some("cluster.example.com".into()),
            cloudflare_proxied: None,
            annotation_only: true,
          }),
        },
      )],
      database: vec![(
        "postgres".into(),
        DatabaseProviderSpec {
          default: true,
          db_operator: Some(DbOperator {
            instance: "postgres".into(),
            env: BTreeMap::new(),
          }),
        },
      )],
      secret: vec![(
        "vault".into(),
        SecretProviderSpec {
          default: true,
          external_secrets: Some(ExternalSecrets {
            store: "vault".into(),
            store_kind: "ClusterSecretStore".into(),
            refresh_interval: "5m".into(),
          }),
        },
      )],
      ..Default::default()
    }
  }

  fn full() -> App {
    app(json!({
      "image": "ghcr.io/org/web:1",
      "replicas": 2,
      "command": ["/bin/web"],
      "env": { "MODE": "prod" },
      "ports": [{ "name": "http", "port": 8080 }],
      "hosts": [
        { "host": "a.example.com" },
        { "host": "b.example.com", "cert": "cloudflare", "paths": [{ "path": "/x" }] },
        { "host": "c.example.com" },
      ],
      "probes": { "readiness": { "path": "/health" } },
      "volumes": [{ "name": "data", "mountPath": "/data", "size": "1Gi", "storageClass": "longhorn" }],
      "files": [{ "path": "/etc/web.toml", "content": "a = 1" }],
      "secrets": {
        "generate": [{ "key": "SECRET_KEY_BASE" }],
        "external": [{ "key": "apps/web" }],
        "files": [{ "path": "/run/key", "key": "SECRET_KEY_BASE" }, { "path": "/run/token", "key": "TOKEN" }],
      },
      "imagePullSecrets": ["ghcr"],
      "database": {},
    }))
  }

  #[test]
  fn renders_full_app() {
    let plan = plan(&full(), &providers(), "ghcr.io/org/web:1@sha256:abc").unwrap();
    let deploy = find(&plan.objects, "Deployment", "web");
    let spec = &deploy.data["spec"];
    assert_eq!(spec["replicas"], 2);
    assert_eq!(spec["strategy"]["type"], "Recreate");
    let pod = &spec["template"]["spec"];
    let c = &pod["containers"][0];
    assert_eq!(c["image"], "ghcr.io/org/web:1@sha256:abc");
    assert_eq!(c["imagePullPolicy"], "IfNotPresent");
    assert_eq!(c["command"][0], "/bin/web");
    assert_eq!(c["readinessProbe"]["httpGet"]["port"], "http");
    assert_eq!(c["env"][0]["name"], "DATABASE_URL");
    let env_from: Vec<String> = c["envFrom"]
      .as_array()
      .unwrap()
      .iter()
      .map(|e| {
        e["configMapRef"]["name"]
          .as_str()
          .or(e["secretRef"]["name"].as_str())
          .unwrap()
          .to_string()
      })
      .collect();
    assert_eq!(
      env_from,
      ["web-env", "web-values", "web-generated", "web-ext-0"]
    );
    assert_eq!(pod["imagePullSecrets"][0]["name"], "ghcr");

    let projected = &pod["volumes"][2]["projected"]["sources"];
    assert_eq!(projected[0]["secret"]["items"][0]["key"], "TOKEN");
    assert_eq!(projected[1]["secret"]["name"], "web-generated");
    assert_eq!(projected[1]["secret"]["items"][0]["key"], "SECRET_KEY_BASE");

    let pvc = find(&plan.objects, "PersistentVolumeClaim", "web-data");
    assert_eq!(pvc.data["spec"]["storageClassName"], "longhorn");
    find(&plan.objects, "ConfigMap", "web-files");
    find(&plan.objects, "Service", "web");
    find(&plan.objects, "Database", "web");
    find(&plan.objects, "ExternalSecret", "web-ext-0");

    // one certificate for both default hosts, the existing secret for the other
    let cert = find(&plan.objects, "Certificate", "web-letsencrypt");
    assert_eq!(
      cert.data["spec"]["dnsNames"],
      json!(["a.example.com", "c.example.com"])
    );
    let b = find(&plan.objects, "Ingress", "web-b-example-com");
    assert_eq!(b.data["spec"]["tls"][0]["secretName"], "cf");
    assert_eq!(b.data["spec"]["rules"][0]["http"]["paths"][0]["path"], "/x");
    let a = find(&plan.objects, "Ingress", "web-a-example-com");
    assert_eq!(
      a.data["spec"]["tls"][0]["secretName"],
      "web-letsencrypt-tls"
    );
    let annotations = a.metadata.annotations.as_ref().unwrap();
    assert_eq!(
      annotations["external-dns.kubernetes.io/hostname"],
      "a.example.com"
    );

    assert_eq!(
      plan.urls,
      [
        "https://a.example.com",
        "https://b.example.com",
        "https://c.example.com"
      ]
    );
    let conditions: Vec<&str> = plan.checks.iter().map(|c| c.condition).collect();
    assert!(conditions.contains(&"Database"));
    assert!(conditions.contains(&"Certificate"));
    assert!(conditions.contains(&"Secrets"));
  }

  #[test]
  fn minimal_app_without_providers() {
    let app = app(json!({ "image": "nginx" }));
    let plan = plan(&app, &Providers::default(), "nginx").unwrap();
    assert_eq!(plan.objects.len(), 1, "{:#?}", plan.objects);
    let deploy = find(&plan.objects, "Deployment", "web");
    let c = &deploy.data["spec"]["template"]["spec"]["containers"][0];
    assert_eq!(c["imagePullPolicy"], "Always");
    assert_eq!(deploy.data["spec"]["strategy"]["type"], "RollingUpdate");
    assert!(plan.urls.is_empty());
  }

  #[test]
  fn hosts_without_cert_or_dns_provider_use_http() {
    let app = app(json!({
      "image": "nginx",
      "ports": [{ "name": "http", "port": 80 }],
      "hosts": [{ "host": "a.example.com" }],
    }));
    let providers = Providers {
      ingress: providers().ingress,
      ..Default::default()
    };
    let plan = plan(&app, &providers, "nginx").unwrap();
    assert_eq!(plan.urls, ["http://a.example.com"]);
    let ingress = find(&plan.objects, "Ingress", "web-a-example-com");
    assert!(ingress.data["spec"].get("tls").is_none());
  }

  #[test]
  fn missing_providers_are_pending() {
    let host = app(json!({
      "image": "nginx",
      "ports": [{ "name": "http", "port": 80 }],
      "hosts": [{ "host": "a.example.com" }],
    }));
    assert!(matches!(
      plan(&host, &Providers::default(), "nginx"),
      Err(PlanError::Pending(_))
    ));
    let named_cert = app(json!({
      "image": "nginx",
      "ports": [{ "name": "http", "port": 80 }],
      "hosts": [{ "host": "a.example.com", "cert": "nope" }],
    }));
    assert!(matches!(
      plan(&named_cert, &providers(), "nginx"),
      Err(PlanError::Pending(_))
    ));
    let db = app(json!({ "image": "nginx", "database": {} }));
    assert!(matches!(
      plan(&db, &Providers::default(), "nginx"),
      Err(PlanError::Pending(_))
    ));
  }

  #[test]
  fn restart_annotation_and_config_hash_reach_the_pod() {
    let mut a = app(json!({ "image": "nginx", "env": { "A": "1" } }));
    let first = plan(&a, &Providers::default(), "nginx").unwrap();
    let hash = |p: &Plan| {
      find(&p.objects, "Deployment", "web").data["spec"]["template"]["metadata"]["annotations"]
        .clone()
    };
    let before = hash(&first);

    a.spec.env.insert("A".into(), "2".into());
    a.metadata
      .annotations
      .get_or_insert_default()
      .insert(RESTART_ANNOTATION.into(), "now".into());
    let after = hash(&plan(&a, &Providers::default(), "nginx").unwrap());
    assert_ne!(before[HASH_ANNOTATION], after[HASH_ANNOTATION]);
    assert_eq!(after[RESTART_ANNOTATION], "now");
  }
}
