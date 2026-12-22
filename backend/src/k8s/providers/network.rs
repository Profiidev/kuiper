//! Egress restrictions of apps.
use std::collections::BTreeSet;

use kube::ResourceExt;
use serde_json::json;

use super::{Contribution, Integration, PlanResult, owned};
use crate::k8s::{
  crd::{App, NetworkClaim, NetworkPolicyProviderSpec},
  render::APP_LABEL,
};

impl Integration for NetworkPolicyProviderSpec {
  type Claim = NetworkClaim;

  fn contribute(&self, app: &App, claim: &NetworkClaim) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    if let Some(cilium) = &self.cilium {
      let ports: BTreeSet<u16> = cilium
        .egress_ports
        .iter()
        .chain(&claim.egress_ports)
        .copied()
        .collect();
      let name = app.name_any();
      // the cluster's default deny already allows cluster-internal traffic, so only the
      // internet needs rules
      out.objects.push(owned(
        app,
        "cilium.io/v2",
        "CiliumNetworkPolicy",
        &format!("{name}-egress"),
        json!({ "spec": {
          "endpointSelector": { "matchLabels": { APP_LABEL: name } },
          "egress": [{
            "toCIDRSet": [{
              "cidr": "0.0.0.0/0",
              "except": ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"],
            }],
            "toPorts": [{ "ports": ports.iter().map(|p| json!({
              "port": p.to_string(), "protocol": "TCP",
            })).collect::<Vec<_>>() }],
          }],
        }}),
      ));
    }
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use super::*;
  use crate::k8s::{
    crd::Cilium,
    providers::test::{app, find},
  };

  #[test]
  fn cilium_allows_union_of_ports() {
    let spec = NetworkPolicyProviderSpec {
      cilium: Some(Cilium {
        egress_ports: vec![443],
      }),
      ..Default::default()
    };
    let claim = NetworkClaim {
      provider: None,
      egress_ports: vec![587, 443],
    };
    let out = spec
      .contribute(&app(json!({ "image": "nginx" })), &claim)
      .unwrap();
    let policy = find(&out.objects, "CiliumNetworkPolicy", "web-egress");
    let spec = &policy.data["spec"];
    assert_eq!(spec["endpointSelector"]["matchLabels"][APP_LABEL], "web");
    let ports = &spec["egress"][0]["toPorts"][0]["ports"];
    assert_eq!(ports.as_array().unwrap().len(), 2);
    assert_eq!(ports[0]["port"], "443");
    assert_eq!(ports[1]["port"], "587");
    assert_eq!(spec["egress"][0]["toCIDRSet"][0]["except"][0], "10.0.0.0/8");
  }
}
