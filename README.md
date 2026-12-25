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
- `action/` the GitHub Action (`action.yml`), its bundle `action/dist/index.cjs` is committed:
  run `npm run build` in `action/` after changes
- `cli/` the `kuiper` CLI, built by `nix build` (`flake.nix`)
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
    groups: [Web Users] # users or groups, at least one
    users: [jane@example.com] # emails of Positron users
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
when the digest changed. It logs in with an access token (see below) that may redeploy the app:

```sh
curl -X POST -H "Authorization: Bearer $KUIPER_TOKEN" https://kuiper.example.com/api/webhook/<app>
```

The body `{ "tag": "v2" }` first points an app whose image is on the built-in registry at that
tag. The Webhook tab of an app shows the URL and ready workflow steps. Private registries use the
`imagePullSecrets` of the app.

### GitHub Action

The action logs in to the built-in registry, names the image of the app for
`docker/build-push-action` and redeploys after the job succeeded. It only does what its inputs
allow: without `registry` it only redeploys, right away; without `url` it only logs in.

```yaml
- uses: profiidev/kuiper@v0
  id: kuiper
  with:
    url: https://kuiper.example.com
    registry: registry.example.com
    token: ${{ secrets.KUIPER_TOKEN }}
    app: web
    tag: ${{ github.sha }} # latest if empty
- uses: docker/setup-buildx-action@v4
- uses: docker/build-push-action@v7
  with:
    push: true
    tags: ${{ steps.kuiper.outputs.image }}
```

`deploy` picks when to redeploy: `auto` (default: after the job with a registry, else right
away), `main`, `post` or `false`. The action does not log out again, like `docker/login-action`
with `logout: false`; use ephemeral runners or log out yourself on shared ones.

## CLI

`kuiper` pushes a local image to the built-in registry and creates the app, or redeploys it if
it exists, then waits until the rollout is ready. It needs the `docker` CLI.

```sh
nix run github:profiidev/kuiper -- login --url https://kuiper.example.com
kuiper deploy web myapp:v2 --port 8080 --host web.example.com --env LOG=info
kuiper apps
```

`login` opens `/auth/cli` in the browser, which hands a one-time code to the CLI on
`localhost:47391`; the code can also be pasted while the CLI waits. The CLI gets an access token
named `CLI-<time>` that expires after `CLI_TOKEN_DAYS` (30) days and can be revoked under
Registry > Tokens. `login <token>` saves a token without the browser, e.g. in CI. The config
lives in `~/.local/share/kuiper/config.json`.

`deploy` checks the image right away, a typo is asked again in a terminal. A public image
(Docker Hub, ghcr.io, any registry that allows anonymous pulls) is not pushed: the app uses it
pinned to a digest, the one of the local copy if it was pulled from there, else the current one
of the tag. Images built locally go through the built-in registry. An existing app gets a new
public image through an update of its spec, the same one only a redeploy.

In a terminal every command asks for what is missing (the URL, the app name, the image), without
one it fails instead. `deploy <app> <image>` tags the image as `<registry>/<app>:<tag>` (the tag
of the local image, `--tag` to override) and pushes it with a temporary docker config, the token
never lands in `~/.docker`. A new app takes `--port`, `--host`, `--env`, `--secret` and `--replicas`; an existing
app keeps its settings and only gets the new image. In a terminal, after the name and the image,
a new app gets one multiselect of what to set up (Expose, env variables, database, S3 storage,
OIDC login, network policy, the last four only with a ready provider), and only the chosen
parts ask further: Expose asks the port (prefilled with the image's `EXPOSE`), an optional host and for a host its ingress, cert and
DNS provider (or none), an integration its provider. Flags do the same without prompts: `--ingress`, `--cert`, `--dns` take
a provider or `none`, `--proxied true|false`, `--database`, `--storage`, `--oidc`, `--network`
take an optional provider, `--oidc-group`, `--oidc-user`, `--oidc-redirect`, `--forward-auth`
and `--egress-port` configure OIDC and the network policy. `--no-wait` returns right after the
deploy request, `--timeout` (default 300 seconds) bounds the wait.

The app API takes access tokens as `Authorization: Bearer`: tokens limited to apps list and read
only their apps and create none.

## Built-in registry

Kuiper can run its own image registry, so images need no push to ghcr or Docker Hub. Zot stores
the images (in S3 with the Helm chart), Kuiper hands out the tokens Zot checks:

- Users log in with a personal access token from the Registry page, never with their password:
  `docker login registry.example.com -u token` with the token as the password. A token can pull,
  push, delete and redeploy every app its user can access, or be limited to some apps with a
  rule per app that allows each of these actions. Rules name existing apps and are removed with
  their app, so a limited token can not reserve a new name. The same tokens log in to the webhook.
- App `web` owns only the repository `web` and may only use that image of the registry. Apps with
  an image of the registry get the pull secret `<app>-registry` by themselves, it can only pull
  their own image.
- Pushing to a name no app has yet reserves the name, if the user may create apps. Only that user
  can pull and push it until they create the app with that name, which then takes over the images.
  A user holds at most `REGISTRY_MAX_RESERVATIONS` (10) reservations, admins have no limit.
  Admins see every reservation, can release one and may create an app on a name reserved by
  someone else. A reservation ends with its last image, after `REGISTRY_KEEP_DAYS`.
- Every hour images no app needs are removed: an image stays while it runs, while it is one of
  the last `REGISTRY_KEEP_DEPLOYS` (3) deploys of its repository, and while it was deployed or
  pushed within `REGISTRY_KEEP_DAYS` (3) days. Deleting an app deletes its repositories.

| Variable            | Default           |                                                                                 |
| ------------------- | ----------------- | ------------------------------------------------------------------------------- |
| `REGISTRY_HOST`     | empty, off        | host of image names, e.g. `registry.example.com`                                |
| `REGISTRY_URL`      |                   | how Kuiper reaches Zot, e.g. `http://kuiper-registry.kuiper.svc:5000`           |
| `REGISTRY_SERVICE`  | `kuiper-registry` | `service` of the Zot bearer config                                              |
| `POD_NAMESPACE`     |                   | Kuiper writes the public token key to the ConfigMap `kuiper-registry-key` there |
| `REGISTRY_KEY_FILE` |                   | writes the public key to this file instead, for setups without a cluster        |

Zot needs `http.compat: ["docker2s2"]` for images pushed by docker. Large layers are uploaded in
one request: a proxy in front of the registry must allow big bodies and long requests, Cloudflare
proxying limits uploads to 100 MB, so use a DNS-only host for the registry there.

In the dev stack Zot stores images on a volume. Push to `registry.localhost:5000` and use images
like `registry.localhost:5000/<app>:latest` in apps; the host and k3s both reach it.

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
