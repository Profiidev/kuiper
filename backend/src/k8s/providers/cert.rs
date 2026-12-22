//! Certificates of app hosts.
use kube::ResourceExt;
use serde_json::json;

use super::{Check, Contribution, Integration, PlanResult, ReadyWhen, owned};
use crate::k8s::crd::{App, CertProviderSpec};

pub const CONDITION: &str = "Certificate";

/// The hosts of an app that use one cert provider.
pub struct CertClaim {
  pub provider: String,
  pub hosts: Vec<String>,
}

impl Integration for CertProviderSpec {
  type Claim = CertClaim;

  /// The `ingress` extras of the result apply to the Ingress of the claimed hosts only.
  fn contribute(&self, app: &App, claim: &CertClaim) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    if let Some(cm) = &self.cert_manager {
      let name = format!("{}-{}", app.name_any(), claim.provider);
      let secret = format!("{name}-tls");
      let cert = owned(
        app,
        "cert-manager.io/v1",
        "Certificate",
        &name,
        json!({ "spec": {
          "secretName": secret,
          "dnsNames": claim.hosts,
          "issuerRef": { "name": cm.issuer, "kind": cm.issuer_kind, "group": "cert-manager.io" },
        }}),
      );
      out
        .checks
        .push(Check::on(CONDITION, &cert, ReadyWhen::Condition("Ready")));
      out.objects.push(cert);
      out.ingress.tls_secret = Some(secret);
    }
    if let Some(existing) = &self.existing_secret {
      out.ingress.tls_secret = Some(existing.secret_name.clone());
      out.ingress.client_ca_secret = existing.client_auth_ca_secret.clone();
    }
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use super::*;
  use crate::k8s::{
    crd::{CertManager, ExistingSecret},
    providers::test::{app, find},
  };

  fn claim() -> CertClaim {
    CertClaim {
      provider: "letsencrypt".into(),
      hosts: vec!["a.example.com".into(), "b.example.com".into()],
    }
  }

  #[test]
  fn cert_manager_creates_certificate_for_all_hosts() {
    let spec = CertProviderSpec {
      cert_manager: Some(CertManager {
        issuer: "prod".into(),
        issuer_kind: "ClusterIssuer".into(),
      }),
      ..Default::default()
    };
    let out = spec
      .contribute(&app(json!({ "image": "nginx" })), &claim())
      .unwrap();
    let cert = find(&out.objects, "Certificate", "web-letsencrypt");
    assert_eq!(cert.data["spec"]["dnsNames"][1], "b.example.com");
    assert_eq!(cert.data["spec"]["issuerRef"]["name"], "prod");
    assert_eq!(cert.data["spec"]["secretName"], "web-letsencrypt-tls");
    assert_eq!(
      out.ingress.tls_secret.as_deref(),
      Some("web-letsencrypt-tls")
    );
    assert_eq!(out.checks.len(), 1);
    assert_eq!(out.checks[0].namespace.as_deref(), Some("apps"));
  }

  #[test]
  fn existing_secret_only_references_it() {
    let spec = CertProviderSpec {
      existing_secret: Some(ExistingSecret {
        secret_name: "cloudflare-cert".into(),
        client_auth_ca_secret: Some("cloudflare-ca".into()),
      }),
      ..Default::default()
    };
    let out = spec
      .contribute(&app(json!({ "image": "nginx" })), &claim())
      .unwrap();
    assert!(out.objects.is_empty());
    assert!(out.checks.is_empty());
    assert_eq!(out.ingress.tls_secret.as_deref(), Some("cloudflare-cert"));
    assert_eq!(
      out.ingress.client_ca_secret.as_deref(),
      Some("cloudflare-ca")
    );
  }
}
