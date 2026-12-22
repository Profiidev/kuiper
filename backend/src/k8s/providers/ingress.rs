//! The Ingress of every host of an app.
use k8s_openapi::{
  api::networking::v1::{
    HTTPIngressPath, HTTPIngressRuleValue, Ingress, IngressBackend, IngressRule,
    IngressServiceBackend, IngressSpec, IngressTLS, ServiceBackendPort,
  },
  apimachinery::pkg::apis::meta::v1::ObjectMeta,
};
use kube::ResourceExt;
use serde_json::json;

use super::{
  Contribution, IngressExtras, Integration, PlanError, PlanResult, app_namespace, owned,
  owned_typed,
};
use crate::k8s::crd::{App, Host, IngressProviderSpec};

const TRAEFIK: &str = "traefik.ingress.kubernetes.io";

/// One host and everything other integrations add to its Ingress.
pub struct IngressClaim {
  pub host: Host,
  pub extras: IngressExtras,
}

pub fn ingress_name(app: &App, host: &str) -> String {
  format!("{}-{}", app.name_any(), host.replace('.', "-"))
}

/// Port name of a path or probe, the first port if omitted.
pub fn port_name(app: &App, port: Option<&str>) -> PlanResult<String> {
  match port {
    Some(port) if app.spec.ports.iter().any(|p| p.name == port) => Ok(port.into()),
    Some(port) => Err(PlanError::Invalid(format!("port {port} does not exist"))),
    None => match app.spec.ports.first() {
      Some(port) => Ok(port.name.clone()),
      None => Err(PlanError::Invalid("the app has no ports".into())),
    },
  }
}

impl Integration for IngressProviderSpec {
  type Claim = IngressClaim;

  fn contribute(&self, app: &App, claim: &IngressClaim) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    let Some(traefik) = &self.traefik else {
      return Ok(out);
    };
    let ns = app_namespace(app);
    let name = app.name_any();
    let host = &claim.host;
    let extras = &claim.extras;

    let mut annotations = traefik.annotations.clone();
    annotations.extend(extras.annotations.clone());
    if !traefik.entrypoints.is_empty() {
      annotations.insert(
        format!("{TRAEFIK}/router.entrypoints"),
        traefik.entrypoints.join(","),
      );
    }
    if !extras.middlewares.is_empty() {
      let refs: Vec<String> = extras
        .middlewares
        .iter()
        .map(|m| format!("{ns}-{m}@kubernetescrd"))
        .collect();
      annotations.insert(format!("{TRAEFIK}/router.middlewares"), refs.join(","));
    }
    if let Some(ca) = &extras.client_ca_secret {
      let option = format!("{name}-{ca}");
      out.objects.push(owned(
        app,
        "traefik.io/v1alpha1",
        "TLSOption",
        &option,
        json!({ "spec": { "clientAuth": {
          "clientAuthType": "RequireAndVerifyClientCert",
          "secretNames": [ca],
        }}}),
      ));
      annotations.insert(
        format!("{TRAEFIK}/router.tls.options"),
        format!("{ns}-{option}@kubernetescrd"),
      );
    }

    let default_path = [crate::k8s::crd::HostPath {
      path: "/".into(),
      port: None,
    }];
    let paths = if host.paths.is_empty() {
      &default_path[..]
    } else {
      &host.paths[..]
    };
    let paths = paths
      .iter()
      .map(|p| {
        Ok(HTTPIngressPath {
          path: Some(p.path.clone()),
          path_type: "Prefix".into(),
          backend: IngressBackend {
            service: Some(IngressServiceBackend {
              name: name.clone(),
              port: Some(ServiceBackendPort {
                name: Some(port_name(app, p.port.as_deref())?),
                ..Default::default()
              }),
            }),
            ..Default::default()
          },
        })
      })
      .collect::<PlanResult<Vec<_>>>()?;

    let tls = extras.tls_secret.as_ref().map(|secret| {
      annotations.insert(format!("{TRAEFIK}/router.tls"), "true".into());
      vec![IngressTLS {
        hosts: Some(vec![host.host.clone()]),
        secret_name: Some(secret.clone()),
      }]
    });

    out.objects.push(owned_typed(
      app,
      &ingress_name(app, &host.host),
      Ingress {
        metadata: ObjectMeta {
          annotations: Some(annotations),
          ..Default::default()
        },
        spec: Some(IngressSpec {
          ingress_class_name: traefik.ingress_class.clone(),
          rules: Some(vec![IngressRule {
            host: Some(host.host.clone()),
            http: Some(HTTPIngressRuleValue { paths }),
          }]),
          tls,
          ..Default::default()
        }),
        ..Default::default()
      },
    ));
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use std::collections::BTreeMap;

  use super::*;
  use crate::k8s::{
    crd::{HostPath, Traefik},
    providers::test::{app, find},
  };

  fn spec(entrypoints: Vec<String>) -> IngressProviderSpec {
    IngressProviderSpec {
      traefik: Some(Traefik {
        ingress_class: Some("traefik".into()),
        entrypoints,
        annotations: BTreeMap::from([("extra".to_string(), "1".to_string())]),
      }),
      ..Default::default()
    }
  }

  fn web() -> App {
    app(json!({
      "image": "nginx",
      "ports": [{ "name": "http", "port": 80 }, { "name": "api", "port": 81 }],
    }))
  }

  fn host(paths: Vec<HostPath>) -> Host {
    Host {
      host: "a.example.com".into(),
      paths,
      cert: None,
      dns: None,
      proxied: None,
    }
  }

  #[test]
  fn traefik_renders_plain_ingress() {
    let claim = IngressClaim {
      host: host(vec![]),
      extras: IngressExtras::default(),
    };
    let out = spec(vec![]).contribute(&web(), &claim).unwrap();
    let ingress = find(&out.objects, "Ingress", "web-a-example-com");
    let spec = &ingress.data["spec"];
    assert_eq!(spec["ingressClassName"], "traefik");
    let path = &spec["rules"][0]["http"]["paths"][0];
    assert_eq!(path["path"], "/");
    assert_eq!(path["backend"]["service"]["port"]["name"], "http");
    assert!(spec.get("tls").is_none());
    let annotations = ingress.metadata.annotations.as_ref().unwrap();
    assert_eq!(annotations["extra"], "1");
    assert!(!annotations.contains_key(&format!("{TRAEFIK}/router.tls")));
  }

  #[test]
  fn traefik_applies_tls_middlewares_and_client_auth() {
    let mut extras = IngressExtras {
      tls_secret: Some("cert".into()),
      client_ca_secret: Some("cf-ca".into()),
      middlewares: vec!["web-oidc".into()],
      ..Default::default()
    };
    extras
      .annotations
      .insert("external-dns.kubernetes.io/hostname".into(), "a".into());
    let claim = IngressClaim {
      host: host(vec![
        HostPath {
          path: "/api".into(),
          port: Some("api".into()),
        },
        HostPath {
          path: "/".into(),
          port: None,
        },
      ]),
      extras,
    };
    let out = spec(vec!["websecure".into()])
      .contribute(&web(), &claim)
      .unwrap();
    let ingress = find(&out.objects, "Ingress", "web-a-example-com");
    let a = ingress.metadata.annotations.as_ref().unwrap();
    assert_eq!(a[&format!("{TRAEFIK}/router.entrypoints")], "websecure");
    assert_eq!(
      a[&format!("{TRAEFIK}/router.middlewares")],
      "apps-web-oidc@kubernetescrd"
    );
    assert_eq!(
      a[&format!("{TRAEFIK}/router.tls.options")],
      "apps-web-cf-ca@kubernetescrd"
    );
    assert_eq!(a["external-dns.kubernetes.io/hostname"], "a");
    let spec = &ingress.data["spec"];
    assert_eq!(spec["tls"][0]["secretName"], "cert");
    assert_eq!(
      spec["rules"][0]["http"]["paths"][0]["backend"]["service"]["port"]["name"],
      "api"
    );
    let option = find(&out.objects, "TLSOption", "web-cf-ca");
    assert_eq!(option.data["spec"]["clientAuth"]["secretNames"][0], "cf-ca");
  }

  #[test]
  fn unknown_port_is_invalid() {
    let claim = IngressClaim {
      host: host(vec![HostPath {
        path: "/".into(),
        port: Some("nope".into()),
      }]),
      extras: IngressExtras::default(),
    };
    let err = spec(vec![]).contribute(&web(), &claim).unwrap_err();
    assert!(matches!(err, PlanError::Invalid(_)));
    let no_ports = app(json!({ "image": "nginx" }));
    assert!(port_name(&no_ports, None).is_err());
  }
}
