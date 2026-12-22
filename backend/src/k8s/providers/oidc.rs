//! An OIDC client per app, used by the app's own login or by a login in front of it.
use kube::ResourceExt;
use serde_json::json;

use super::{
  Check, Contribution, Integration, PlanError, PlanResult, ReadyWhen, app_namespace, owned,
  secret_env, slug,
};
use crate::k8s::crd::{App, OidcClaim, OidcProviderSpec};

pub const CONDITION: &str = "Oidc";

/// Callback path of the traefik-oidc-auth plugin.
pub const FORWARD_AUTH_CALLBACK: &str = "/oidc/callback";

const POSITRON: &str = "positron.profidev.io/v1alpha1";

/// Name of the client in positron, unique per app.
pub fn client_name(app: &App) -> String {
  format!("kuiper-{}-{}", app_namespace(app), app.name_any())
}

impl Integration for OidcProviderSpec {
  type Claim = OidcClaim;

  fn contribute(&self, app: &App, claim: &OidcClaim) -> PlanResult<Contribution> {
    let mut out = Contribution::default();
    let Some(positron) = &self.positron else {
      return Ok(out);
    };

    let mut paths = Vec::new();
    paths.extend(claim.redirect_path.as_deref());
    if claim.forward_auth {
      paths.push(FORWARD_AUTH_CALLBACK);
    }
    let uris: Vec<String> = app
      .spec
      .hosts
      .iter()
      .flat_map(|h| paths.iter().map(move |p| format!("https://{}{p}", h.host)))
      .collect();
    let Some((redirect_uri, additional)) = uris.split_first() else {
      return Err(PlanError::Invalid(
        "OIDC needs a host and a redirect path or forward auth".into(),
      ));
    };

    let name = app.name_any();
    let secret = format!("{name}-oidc");
    let client = client_name(app);
    let generate: Vec<&str> = if claim.forward_auth {
      vec!["cookie-secret"]
    } else {
      vec![]
    };
    let oauth = owned(
      app,
      POSITRON,
      "OAuthClient",
      &name,
      json!({ "spec": {
        "name": client,
        "redirectUri": redirect_uri,
        "additionalRedirectUris": additional,
        "scopes": positron.scopes,
        "secret": {
          "name": secret,
          "clientIdKey": claim.client_id_key,
          "clientSecretKey": claim.client_secret_key,
          "generate": generate,
        },
        "adopt": true,
      }}),
    );
    out
      .checks
      .push(Check::on(CONDITION, &oauth, ReadyWhen::Condition("Ready")));
    out.objects.push(oauth);

    for group in &claim.groups {
      out.objects.push(owned(
        app,
        POSITRON,
        "OAuthClientAccess",
        &format!("{name}-{}", slug(group)),
        json!({ "spec": { "client": client, "group": group } }),
      ));
    }

    if claim.forward_auth {
      let urn = |key: &str| format!("urn:k8s:secret:{secret}:{key}");
      let middleware = format!("{name}-oidc");
      out.objects.push(owned(
        app,
        "traefik.io/v1alpha1",
        "Middleware",
        &middleware,
        json!({ "spec": { "plugin": { positron.middleware_plugin.clone(): {
          "Secret": urn("cookie-secret"),
          "Provider": {
            "ClientId": urn(&claim.client_id_key),
            "ClientSecret": urn(&claim.client_secret_key),
            "Url": positron.issuer_url,
          },
          "Scopes": positron.scopes,
        }}}}),
      ));
      out.ingress.middlewares.push(middleware);
    }

    out.env = vec![
      secret_env(&claim.client_id_key, &secret, &claim.client_id_key),
      secret_env(&claim.client_secret_key, &secret, &claim.client_secret_key),
    ];
    Ok(out)
  }
}

#[cfg(test)]
mod test {
  use super::*;
  use crate::k8s::{
    crd::Positron,
    providers::test::{app, find},
  };

  fn spec() -> OidcProviderSpec {
    OidcProviderSpec {
      positron: Some(Positron {
        issuer_url: "https://sso.example.com/api/oauth".into(),
        middleware_plugin: "traefik-oidc-auth".into(),
        scopes: vec!["openid".into()],
      }),
      ..Default::default()
    }
  }

  fn hosts() -> serde_json::Value {
    json!({ "image": "nginx", "hosts": [{ "host": "a.example.com" }, { "host": "b.example.com" }] })
  }

  #[test]
  fn positron_creates_client_and_access() {
    let claim = OidcClaim {
      groups: vec!["Sure Admin".into()],
      redirect_path: Some("/auth/callback".into()),
      ..Default::default()
    };
    let out = spec().contribute(&app(hosts()), &claim).unwrap();
    let client = find(&out.objects, "OAuthClient", "web");
    let spec = &client.data["spec"];
    assert_eq!(spec["name"], "kuiper-apps-web");
    assert_eq!(spec["redirectUri"], "https://a.example.com/auth/callback");
    assert_eq!(
      spec["additionalRedirectUris"][0],
      "https://b.example.com/auth/callback"
    );
    assert_eq!(spec["secret"]["name"], "web-oidc");
    assert_eq!(spec["secret"]["clientIdKey"], "OIDC_CLIENT_ID");
    let access = find(&out.objects, "OAuthClientAccess", "web-sure-admin");
    assert_eq!(access.data["spec"]["group"], "Sure Admin");
    assert_eq!(access.data["spec"]["client"], "kuiper-apps-web");
    assert!(out.ingress.middlewares.is_empty());
    assert_eq!(out.env.len(), 2);
  }

  #[test]
  fn forward_auth_adds_middleware_and_cookie_secret() {
    let claim = OidcClaim {
      forward_auth: true,
      ..Default::default()
    };
    let out = spec().contribute(&app(hosts()), &claim).unwrap();
    let client = find(&out.objects, "OAuthClient", "web");
    assert_eq!(
      client.data["spec"]["redirectUri"],
      "https://a.example.com/oidc/callback"
    );
    assert_eq!(
      client.data["spec"]["secret"]["generate"][0],
      "cookie-secret"
    );
    let mw = find(&out.objects, "Middleware", "web-oidc");
    let plugin = &mw.data["spec"]["plugin"]["traefik-oidc-auth"];
    assert_eq!(plugin["Secret"], "urn:k8s:secret:web-oidc:cookie-secret");
    assert_eq!(
      plugin["Provider"]["ClientId"],
      "urn:k8s:secret:web-oidc:OIDC_CLIENT_ID"
    );
    assert_eq!(
      plugin["Provider"]["Url"],
      "https://sso.example.com/api/oauth"
    );
    assert_eq!(out.ingress.middlewares, vec!["web-oidc"]);
  }

  #[test]
  fn needs_host_and_path() {
    let err = spec()
      .contribute(&app(json!({ "image": "nginx" })), &OidcClaim::default())
      .unwrap_err();
    assert!(matches!(err, PlanError::Invalid(_)));
    let err = spec()
      .contribute(&app(hosts()), &OidcClaim::default())
      .unwrap_err();
    assert!(matches!(err, PlanError::Invalid(_)));
  }
}
