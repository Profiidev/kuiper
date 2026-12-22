# Kuiper

Kuiper runs a container on Kubernetes and exposes it via HTTPS. An app is one `App` custom
resource, created from the web UI or with kubectl. Kuiper's operator turns it into a
Deployment, Service, Ingress, ConfigMaps, Secrets and volumes, and asks providers for
everything else: certificates, DNS, databases, S3 buckets, secrets from a vault, OIDC login and
network policies.

Providers are cluster-scoped resources set up once per cluster. Apps pick a provider by name or
use the one marked as `default`, so switching a backend means editing one provider, not every
app.

## Layout

- `backend/` axum backend with the API, the users/groups/settings of the template and the
  operator in `backend/src/k8s/`
- `frontend/` SvelteKit UI
- `backend/tests/k8s-samples.yaml` one provider of every kind and an app that uses them

## Development

```sh
docker compose up
```

starts postgres, a single node k3s with Traefik, the backend (applies the CRDs, then serves on
<http://localhost:5173>) and the frontend. The kubeconfig of the cluster is written to
`dev/k8s/kubeconfig`; devenv sets `KUBECONFIG` to it. Apps are served by Traefik on
<https://localhost:8443>; send the host of the app, e.g.
`curl -k --resolve app.test:8443:127.0.0.1 https://app.test:8443`.

Backend settings, besides those of the template:

| Variable              | Default       | Meaning                                                                |
| --------------------- | ------------- | ---------------------------------------------------------------------- |
| `K8S_ENABLED`         | `false`       | Run the operator and the app API                                       |
| `INSECURE_REGISTRIES` | empty         | Comma separated registries reached via plain HTTP                      |
| `APPS_NAMESPACE`      | `kuiper-apps` | Namespace of all apps; must exist, App resources elsewhere are ignored |
| `KUBECONFIG`          | in-cluster    | Cluster to manage                                                      |

`backend crds` prints the CRDs, `backend crds --apply` applies them to the cluster.

### Tests

```sh
cargo nextest run           # backend unit, API and k3s e2e tests (needs Docker)
cd frontend && npm run test # Vitest and Playwright
```

Every `k8s_*` test starts its own k3s; at most three run at once. They download cert-manager and
the `traefik/whoami` and `registry` images.

## Permissions

| Permission      | Allows                |
| --------------- | --------------------- |
| `app:create`    | Create apps           |
| `app:admin`     | See and edit all apps |
| `provider:view` | List the providers    |

Users see the apps listed in `spec.access` by user or group. The creator is added
automatically. Apps created with kubectl without `access` are only visible to admins.

## The App resource

```yaml
apiVersion: kuiper.profidev.io/v1alpha1
kind: App
metadata:
  name: web
  namespace: kuiper-apps # the apps namespace
spec:
  image: ghcr.io/owner/web:latest
  replicas: 1
  command: ['/app/server'] # optional
  args: ['--port', '8080'] # optional
  ports:
    - name: http
      port: 8080
  hosts:
    - host: web.example.com
      cert: letsencrypt # optional, default cert provider otherwise
      dns: cloudflare # optional, default DNS provider otherwise
      proxied: false # optional, per host override of the DNS provider
      paths: # optional, default `/` to the first port
        - path: /
          port: http
  env:
    LOG_LEVEL: info
  resources: # Kubernetes ResourceRequirements
    limits:
      memory: 256Mi
  probes:
    readiness:
      path: /health
  volumes:
    - name: data
      mountPath: /data
      size: 1Gi
  files:
    - path: /etc/web/config.toml
      content: |
        key = "value"
  secrets:
    generate: # random values, created once and never changed
      - key: SECRET_KEY_BASE
        length: 64
    external: # from a secret provider
      - key: apps/web # all keys of the entry
      - key: apps/shared
        properties: [SMTP_PASSWORD]
    files: # mount a secret value as file
      - path: /etc/web/token
        key: API_TOKEN
  imagePullSecrets: [ghcr]
  ingress: traefik # optional, default ingress provider otherwise
  database: {} # default provider; `provider: name` to pick one
  storage: {}
  oidc:
    groups: [Web Users]
    redirectPath: /auth/callback
    forwardAuth: false # true: login in front of the app via Traefik middleware
  network:
    egressPorts: [587]
  access:
    users: [<user uuid>]
    groups: [<group uuid>]
```

Secret values entered in the UI are stored in the Secret `<app>-values` and never shown again.
All secrets reach the container as environment variables. Changes of config or secrets restart
the pods.

Status: `status.conditions` has one condition per integration and `Ready`, `status.urls` the
URLs of the app, `status.digest` the deployed image digest and `status.history` the last 20
deploys.

All apps live in the apps namespace (`APPS_NAMESPACE`), Kuiper needs workload and secret rights
only there. Deleting an app deletes everything it created, including volumes, the database and
the bucket.

## Redeploy webhook

Kuiper pins the image to its digest. A redeploy resolves the tag again and rolls the pods only
when the digest changed:

```sh
curl -X POST -H "Authorization: Bearer $TOKEN" https://kuiper.example.com/api/webhook/<app>
```

The token is in the Secret `<app>-webhook` and on the Webhook tab of the app, where it can be
regenerated. Private registries use the `imagePullSecrets` of the app.

## Providers

Every provider resource has `default: true|false` and exactly one variant. Its status says
whether the operator the variant needs is installed.

### IngressProvider

```yaml
apiVersion: kuiper.profidev.io/v1alpha1
kind: IngressProvider
metadata:
  name: traefik
spec:
  default: true
  traefik:
    ingressClass: traefik # optional
    entrypoints: [websecure] # optional
    annotations: {} # optional, added to every Ingress
```

### CertProvider

```yaml
# cert-manager Certificate per app
spec:
  certManager:
    issuer: letsencrypt-prod
    issuerKind: ClusterIssuer # default
---
# A TLS secret that already exists in the apps namespace, e.g. a Cloudflare origin certificate.
# With clientAuthCaSecret a Traefik TLSOption enforces authenticated origin pulls.
spec:
  existingSecret:
    secretName: cloudflare-cert
    clientAuthCaSecret: cloudflare-ca-cert
```

### DnsProvider

```yaml
# external-dns annotations on the Ingress
spec:
  externalDns:
    target: cluster.example.com
    cloudflareProxied: true
    annotationOnly: true # default, sets ingress-hostname-source: annotation-only
```

### DatabaseProvider

```yaml
# db-operator (kinda.rocks) Database; the app gets DATABASE_URL
spec:
  dbOperator:
    instance: postgres
    env: {} # optional, extra secret templates
```

Per app `database.env` overrides or adds templates.

### StorageProvider

```yaml
# GarageBucket <app> (global alias <apps namespace>-<app>) and key; the app gets S3_* variables
spec:
  garage:
    cluster: garage
    clusterNamespace: garage
```

The bucket and key live in the apps namespace. Allow them to use the cluster once with a
GarageReferenceGrant in the namespace of the cluster:

```yaml
apiVersion: garage.rajsingh.info/v1beta1
kind: GarageReferenceGrant
metadata:
  name: kuiper-apps
  namespace: garage
spec:
  from:
    - kind: GarageBucket
      namespace: kuiper-apps
    - kind: GarageKey
      namespace: kuiper-apps
  to:
    - kind: GarageCluster
      name: garage
```

### SecretProvider

```yaml
# external-secrets ExternalSecret per entry of secrets.external
spec:
  externalSecrets:
    store: vault
    storeKind: ClusterSecretStore # default
    refreshInterval: 5m # default
```

### OidcProvider

```yaml
# Positron OAuthClient and OAuthClientAccess per group; the app gets OIDC_CLIENT_ID and
# OIDC_CLIENT_SECRET. forwardAuth uses the traefik-oidc-auth middleware plugin.
spec:
  positron:
    issuerUrl: https://sso.example.com/api/oauth
    middlewarePlugin: traefik-oidc-auth # default
    scopes: [openid, profile, email] # default
```

### NetworkPolicyProvider

```yaml
# CiliumNetworkPolicy that allows egress to public addresses on these ports plus the app's
spec:
  cilium:
    egressPorts: [443]
```

## Adding a provider

1. Add a variant struct to the provider kind in `backend/src/k8s/crd.rs`.
2. Implement `Integration` for it in `backend/src/k8s/providers/`, returning the objects it
   needs and what it adds to the pod and Ingress.
3. List the CRDs it needs in `required_crds` in `backend/src/k8s/mod.rs` and add their API
   groups to the ClusterRole of the Helm chart.
