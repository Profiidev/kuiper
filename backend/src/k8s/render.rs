//! Turns an app and the providers of the cluster into the objects that run it. Pure, so the
//! whole rendering is tested without a cluster.
use std::{
  collections::BTreeMap,
  hash::{DefaultHasher, Hash, Hasher},
};

use k8s_openapi::{
  api::{
    apps::v1::{Deployment, DeploymentSpec, DeploymentStrategy},
    core::v1::{
      ConfigMap, ConfigMapEnvSource, ConfigMapVolumeSource, Container, ContainerPort,
      EnvFromSource, HTTPGetAction, KeyToPath, LocalObjectReference, PersistentVolumeClaim,
      PersistentVolumeClaimSpec, PersistentVolumeClaimVolumeSource, PodSpec, PodTemplateSpec,
      Probe, ProjectedVolumeSource, SecretProjection, Service, ServicePort, ServiceSpec, Volume,
      VolumeMount, VolumeProjection, VolumeResourceRequirements,
    },
  },
  apimachinery::pkg::{
    api::resource::Quantity,
    apis::meta::v1::{LabelSelector, ObjectMeta},
    util::intstr::IntOrString,
  },
};
use kube::{ResourceExt, api::DynamicObject};

use super::{
  crd::{
    App, CertProviderSpec, DatabaseProviderSpec, DnsProviderSpec, HttpProbe, IngressProviderSpec,
    NetworkPolicyProviderSpec, OidcProviderSpec, SecretProviderSpec, StorageProviderSpec,
  },
  providers::{
    Check, Contribution, Integration, PlanError, PlanResult,
    cert::CertClaim,
    ingress::{IngressClaim, port_name},
    owned_typed, pick,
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
  pub objects: Vec<DynamicObject>,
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

/// Provider of a host setting: `null` turns it off, a missing one picks the default.
fn chosen<'a, S>(
  category: &str,
  providers: &'a [(String, S)],
  choice: &Option<Option<String>>,
  is_default: impl Fn(&S) -> bool,
) -> PlanResult<Option<(&'a str, &'a S)>> {
  match choice {
    Some(None) => Ok(None),
    _ => optional(
      category,
      providers,
      choice.as_ref().and_then(Option::as_deref),
      is_default,
    ),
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
  if spec.hosts.is_empty() || spec.ingress == Some(None) {
    return Ok(());
  }
  let (_, ingress) = pick(
    "ingress",
    &providers.ingress,
    spec.ingress.clone().flatten().as_deref(),
    |p| p.default,
  )?;

  // one certificate per provider covers all of its hosts
  let mut certs: BTreeMap<&str, (&CertProviderSpec, Vec<String>)> = BTreeMap::new();
  let mut host_certs = Vec::new();
  for host in &spec.hosts {
    let cert = chosen("cert", &providers.cert, &host.cert, |p| p.default)?;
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
    if let Some((_, dns)) = chosen("DNS", &providers.dns, &host.dns, |p| p.default)? {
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
    objects.push(owned_typed(
      app,
      &config,
      ConfigMap {
        data: Some(spec.env.clone()),
        ..Default::default()
      },
    ));
    env_from.push(EnvFromSource {
      config_map_ref: Some(ConfigMapEnvSource {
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

  let mut volumes: Vec<Volume> = Vec::new();
  let mut mounts: Vec<VolumeMount> = Vec::new();
  for volume in &spec.volumes {
    let claim = format!("{name}-{}", volume.name);
    objects.push(owned_typed(
      app,
      &claim,
      PersistentVolumeClaim {
        spec: Some(PersistentVolumeClaimSpec {
          access_modes: Some(vec![volume.access_mode.clone()]),
          resources: Some(VolumeResourceRequirements {
            requests: Some(BTreeMap::from([(
              "storage".to_string(),
              Quantity(volume.size.clone()),
            )])),
            ..Default::default()
          }),
          storage_class_name: volume.storage_class.clone(),
          ..Default::default()
        }),
        ..Default::default()
      },
    ));
    volumes.push(Volume {
      name: volume.name.clone(),
      persistent_volume_claim: Some(PersistentVolumeClaimVolumeSource {
        claim_name: claim,
        ..Default::default()
      }),
      ..Default::default()
    });
    mounts.push(VolumeMount {
      name: volume.name.clone(),
      mount_path: volume.mount_path.clone(),
      ..Default::default()
    });
  }

  let file_mount = |volume: &str, path: &str, i: usize| VolumeMount {
    name: volume.into(),
    mount_path: path.into(),
    sub_path: Some(format!("file-{i}")),
    read_only: Some(true),
    ..Default::default()
  };

  if !spec.files.is_empty() {
    let config = format!("{name}-files");
    let data = spec
      .files
      .iter()
      .enumerate()
      .map(|(i, f)| (format!("file-{i}"), f.content.clone()))
      .collect();
    objects.push(owned_typed(
      app,
      &config,
      ConfigMap {
        data: Some(data),
        ..Default::default()
      },
    ));
    volumes.push(Volume {
      name: "kuiper-files".into(),
      config_map: Some(ConfigMapVolumeSource {
        name: config,
        ..Default::default()
      }),
      ..Default::default()
    });
    for (i, file) in spec.files.iter().enumerate() {
      mounts.push(file_mount("kuiper-files", &file.path, i));
    }
  }

  if !spec.secrets.files.is_empty() {
    // a key only exists in one of both secrets
    let (generated, values): (Vec<KeyToPath>, Vec<KeyToPath>) = spec
      .secrets
      .files
      .iter()
      .enumerate()
      .map(|(i, f)| KeyToPath {
        key: f.key.clone(),
        path: format!("file-{i}"),
        ..Default::default()
      })
      .partition(|item| spec.secrets.generate.iter().any(|g| g.key == item.key));
    let source = |secret: String, items: Vec<KeyToPath>| VolumeProjection {
      secret: Some(SecretProjection {
        name: secret,
        items: Some(items),
        optional: Some(true),
      }),
      ..Default::default()
    };
    let mut sources = vec![source(values_secret(app), values)];
    if !generated.is_empty() {
      sources.push(source(generated_secret(app), generated));
    }
    volumes.push(Volume {
      name: "kuiper-secret-files".into(),
      projected: Some(ProjectedVolumeSource {
        sources: Some(sources),
        ..Default::default()
      }),
      ..Default::default()
    });
    for (i, file) in spec.secrets.files.iter().enumerate() {
      mounts.push(file_mount("kuiper-secret-files", &file.path, i));
    }
  }

  volumes.extend(extra.volumes.iter().cloned());
  mounts.extend(extra.volume_mounts.iter().cloned());

  let probe = |probe: &Option<HttpProbe>| -> PlanResult<Option<Probe>> {
    probe
      .as_ref()
      .map(|probe| {
        Ok(Probe {
          http_get: Some(HTTPGetAction {
            path: Some(probe.path.clone()),
            port: IntOrString::String(port_name(app, probe.port.as_deref())?),
            ..Default::default()
          }),
          ..Default::default()
        })
      })
      .transpose()
  };
  let container = Container {
    name: "app".into(),
    image: Some(image.into()),
    image_pull_policy: Some(
      if image.contains('@') {
        "IfNotPresent"
      } else {
        "Always"
      }
      .into(),
    ),
    env: Some(extra.env.clone()),
    env_from: Some(env_from),
    ports: Some(
      spec
        .ports
        .iter()
        .map(|p| ContainerPort {
          name: Some(p.name.clone()),
          container_port: p.port,
          ..Default::default()
        })
        .collect(),
    ),
    volume_mounts: Some(mounts),
    command: spec.command.clone(),
    args: spec.args.clone(),
    resources: spec.resources.clone(),
    liveness_probe: probe(&spec.probes.liveness)?,
    readiness_probe: probe(&spec.probes.readiness)?,
    ..Default::default()
  };

  let mut annotations = BTreeMap::from([(HASH_ANNOTATION.to_string(), config_hash(app))]);
  if let Some(restart) = app.annotations().get(RESTART_ANNOTATION) {
    annotations.insert(RESTART_ANNOTATION.into(), restart.clone());
  }
  let labels = BTreeMap::from([(APP_LABEL.to_string(), name.clone())]);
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
  objects.push(owned_typed(
    app,
    &name,
    Deployment {
      spec: DeploymentSpec {
        replicas: Some(spec.replicas),
        selector: LabelSelector {
          match_labels: Some(labels.clone()),
          ..Default::default()
        },
        strategy: Some(DeploymentStrategy {
          type_: Some(strategy.into()),
          ..Default::default()
        }),
        template: PodTemplateSpec {
          metadata: Some(ObjectMeta {
            labels: Some(labels.clone()),
            annotations: Some(annotations),
            ..Default::default()
          }),
          spec: Some(PodSpec {
            containers: vec![container],
            volumes: Some(volumes),
            image_pull_secrets: Some(
              spec
                .image_pull_secrets
                .iter()
                .map(|s| LocalObjectReference { name: s.clone() })
                .collect(),
            ),
            ..Default::default()
          }),
        },
        ..Default::default()
      },
      ..Default::default()
    },
  ));

  if !spec.ports.is_empty() {
    objects.push(owned_typed(
      app,
      &name,
      Service {
        spec: Some(ServiceSpec {
          selector: Some(labels),
          ports: Some(
            spec
              .ports
              .iter()
              .map(|p| ServicePort {
                name: Some(p.name.clone()),
                port: p.port,
                target_port: Some(IntOrString::String(p.name.clone())),
                ..Default::default()
              })
              .collect(),
          ),
          ..Default::default()
        }),
        ..Default::default()
      },
    ));
  }
  Ok(objects)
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
  use serde_json::json;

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
  fn null_turns_off_cert_dns_and_ingress() {
    let off = app(json!({
      "image": "nginx",
      "ports": [{ "name": "http", "port": 80 }],
      "hosts": [{ "host": "a.example.com", "cert": null, "dns": null }],
    }));
    assert_eq!(off.spec.hosts[0].cert, Some(None));
    let plan_off = plan(&off, &providers(), "nginx").unwrap();
    assert_eq!(plan_off.urls, ["http://a.example.com"]);
    let ingress = find(&plan_off.objects, "Ingress", "web-a-example-com");
    assert!(ingress.data["spec"].get("tls").is_none());
    assert!(
      ingress
        .metadata
        .annotations
        .as_ref()
        .is_none_or(|a| !a.contains_key("external-dns.kubernetes.io/hostname"))
    );

    let no_ingress = app(json!({
      "image": "nginx",
      "ports": [{ "name": "http", "port": 80 }],
      "hosts": [{ "host": "a.example.com" }],
      "ingress": null,
    }));
    let plan_none = plan(&no_ingress, &Providers::default(), "nginx").unwrap();
    assert!(plan_none.urls.is_empty());
    assert_eq!(plan_none.objects.len(), 2, "{:#?}", plan_none.objects);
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
