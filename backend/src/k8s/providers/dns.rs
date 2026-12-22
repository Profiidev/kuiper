//! DNS records of app hosts.
use super::{Contribution, Integration, PlanResult};
use crate::k8s::crd::{App, DnsProviderSpec, Host};

const PREFIX: &str = "external-dns.kubernetes.io";

impl Integration for DnsProviderSpec {
  type Claim = Host;

  /// The `ingress` extras of the result apply to the Ingress of the claimed host only.
  fn contribute(&self, _app: &App, host: &Host) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    if let Some(dns) = &self.external_dns {
      let annotations = &mut out.ingress.annotations;
      annotations.insert(format!("{PREFIX}/hostname"), host.host.clone());
      if let Some(target) = &dns.target {
        annotations.insert(format!("{PREFIX}/target"), target.clone());
      }
      if let Some(proxied) = host.proxied.or(dns.cloudflare_proxied) {
        annotations.insert(format!("{PREFIX}/cloudflare-proxied"), proxied.to_string());
      }
      if dns.annotation_only {
        annotations.insert(
          format!("{PREFIX}/ingress-hostname-source"),
          "annotation-only".into(),
        );
      }
    }
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use serde_json::json;

  use super::*;
  use crate::k8s::{crd::ExternalDns, providers::test::app};

  fn host(proxied: Option<bool>) -> Host {
    Host {
      host: "a.example.com".into(),
      paths: vec![],
      cert: None,
      dns: None,
      proxied,
    }
  }

  fn spec(target: Option<&str>, proxied: Option<bool>, annotation_only: bool) -> DnsProviderSpec {
    DnsProviderSpec {
      external_dns: Some(ExternalDns {
        target: target.map(Into::into),
        cloudflare_proxied: proxied,
        annotation_only,
      }),
      ..Default::default()
    }
  }

  #[test]
  fn external_dns_sets_annotations() {
    let app = app(json!({ "image": "nginx" }));
    let out = spec(Some("cluster.example.com"), Some(true), true)
      .contribute(&app, &host(None))
      .unwrap();
    let a = &out.ingress.annotations;
    assert_eq!(a[&format!("{PREFIX}/hostname")], "a.example.com");
    assert_eq!(a[&format!("{PREFIX}/target")], "cluster.example.com");
    assert_eq!(a[&format!("{PREFIX}/cloudflare-proxied")], "true");
    assert_eq!(
      a[&format!("{PREFIX}/ingress-hostname-source")],
      "annotation-only"
    );
  }

  #[test]
  fn host_overrides_proxy_and_unset_values_are_left_out() {
    let app = app(json!({ "image": "nginx" }));
    let out = spec(None, Some(true), false)
      .contribute(&app, &host(Some(false)))
      .unwrap();
    let a = &out.ingress.annotations;
    assert_eq!(a[&format!("{PREFIX}/cloudflare-proxied")], "false");
    assert!(!a.contains_key(&format!("{PREFIX}/target")));
    assert!(!a.contains_key(&format!("{PREFIX}/ingress-hostname-source")));

    let out = spec(None, None, false)
      .contribute(&app, &host(None))
      .unwrap();
    assert_eq!(out.ingress.annotations.len(), 1);
  }
}
