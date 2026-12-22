import z from 'zod';
import type { FormValue } from '@profidev/pleiades/components/form/types';
import type { AppSpec, Host, HttpProbe } from '#lib/client/index.ts';
import {
  CLUSTER_DEFAULT,
  DEFAULT,
  FIRST_PORT,
  INHERIT,
  OFF,
  STORAGE_KEYS
} from './spec';

const dnsName = z
  .string()
  .min(1, 'Required')
  .max(63, 'At most 63 characters')
  .regex(
    /^[a-z0-9](?:[-a-z0-9]*[a-z0-9])?$/,
    'Lowercase letters, digits and dashes only'
  );
const envKey = z
  .string()
  .trim()
  .regex(/^[A-Za-z_][A-Za-z0-9_.-]*$/, 'Letters, digits and _ . - only');
const absolutePath = z.string().trim().regex(/^\//, 'Must start with /');
const quantity = z
  .string()
  .trim()
  .regex(/^(?:\d+(?:\.\d+)?(?:[KMGTPE]i?|m)?)?$/, 'Like 500m, 1, 256Mi or 1Gi');

/** Selects hold their value as a list with one entry. */
const select = (value: string) => z.array(z.string()).default([value]);
const one = (value: string[], fallback: string) => value[0] ?? fallback;

/** Marks the field of every row whose value an earlier row already uses. */
const unique =
  (field: string, what: string) =>
  (rows: Record<string, unknown>[], ctx: z.RefinementCtx) => {
    const seen = new Set<unknown>();
    for (const [i, row] of rows.entries()) {
      const value = row[field];
      if (value !== '' && seen.has(value)) {
        ctx.addIssue({
          code: 'custom',
          message: `${what} is used twice`,
          path: [i, field]
        });
      }
      seen.add(value);
    }
  };

/** A list of rows, optionally with a field that must be unique. */
const list = <T extends z.ZodType<Record<string, unknown>>>(
  row: T,
  field?: string,
  what = 'Value'
) =>
  z
    .array(row)
    .superRefine(field ? unique(field, what) : () => {})
    .default([]);

const keyValue = z.object({ key: envKey, value: z.string() });
const requiredKeyValue = z.object({
  key: envKey,
  value: z.string().min(1, 'Required')
});

const port = z.object({
  name: z
    .string()
    .regex(
      /^[a-z](?:[-a-z0-9]{0,13}[a-z0-9])?$/,
      'Lowercase, starts with a letter, at most 15 characters'
    ),
  port: z.number().int().min(1).max(65_535)
});

const hostName = z
  .string()
  .trim()
  .regex(
    /^(?:\*\.)?[a-z0-9](?:[-a-z0-9]*[a-z0-9])?(?:\.[a-z0-9](?:[-a-z0-9]*[a-z0-9])?)+$/,
    'A domain name like app.example.com'
  );
const hostPath = z.object({ path: absolutePath, port: select(FIRST_PORT) });

const host = z.object({
  cert: select(DEFAULT),
  dns: select(DEFAULT),
  host: hostName,
  paths: list(hostPath, 'path', 'Path'),
  proxied: select(INHERIT)
});

const noProbe = { enabled: false, path: '/', port: [FIRST_PORT] };
const probe = z
  .object({
    enabled: z.boolean(),
    path: absolutePath,
    port: z.array(z.string())
  })
  .default(noProbe);

const noResources = {
  limitsCpu: '',
  limitsMemory: '',
  requestsCpu: '',
  requestsMemory: ''
};

export const location = z.object({ name: dnsName.default('') });

export const app = z.object({
  image: z.string().trim().min(1, 'Image is required').default(''),
  ports: z
    .array(port)
    .superRefine(unique('name', 'Name'))
    .default([{ name: 'http', port: 80 }]),
  replicas: z.number().int().min(0).max(100).default(1)
});

export const routing = z.object({
  hosts: list(host, 'host', 'Host'),
  ingress: select(DEFAULT)
});

const external = z.object({
  key: z.string().trim().min(1, 'Required'),
  properties: z.array(z.string()),
  provider: z.array(z.string())
});
const file = z.object({ content: z.string(), path: absolutePath });
const generated = z.object({
  key: envKey,
  length: z.number().int().min(8).max(256).nullish()
});

export const config = z.object({
  env: list(keyValue, 'key', 'Key'),
  external: list(external),
  files: list(file, 'path', 'Path'),
  generate: list(generated, 'key', 'Key')
});

/** Secret values of a new app, every value is required. */
export const secretValues = z.object({
  secrets: list(requiredKeyValue, 'key', 'Key')
});

const volume = z.object({
  accessMode: z.array(z.string()),
  mountPath: absolutePath,
  name: dnsName,
  size: quantity.min(1, 'Required'),
  storageClass: select(CLUSTER_DEFAULT)
});

export const storage = z.object({ volumes: list(volume, 'name', 'Name') });

export const integrations = z.object({
  clientIdKey: z.string().trim().default(''),
  clientSecretKey: z.string().trim().default(''),
  database: select(OFF),
  databaseEnv: list(requiredKeyValue, 'key', 'Key'),
  egressPorts: z.array(z.string()).default([]),
  forwardAuth: z.boolean().default(false),
  groups: z.array(z.string()).default([]),
  network: select(OFF),
  oidc: select(OFF),
  oidcGroups: z.array(z.string()).default([]),
  redirectPath: z.string().trim().default(''),
  storage: select(OFF),
  storageKeys: z.record(z.string(), z.string()).default({}),
  users: z.array(z.string()).default([])
});

const secretFile = z.object({ key: envKey, path: absolutePath });

export const advanced = z.object({
  args: z.array(z.string()).default([]),
  command: z.array(z.string()).default([]),
  imagePullSecrets: z.array(z.string()).default([]),
  liveness: probe,
  readiness: probe,
  resources: z
    .object({
      limitsCpu: quantity,
      limitsMemory: quantity,
      requestsCpu: quantity,
      requestsMemory: quantity
    })
    .default(noResources),
  secretFiles: list(secretFile, 'path', 'Path')
});

const fullSpec = app
  .extend(routing.shape)
  .extend(config.shape)
  .extend(storage.shape)
  .extend(integrations.shape)
  .extend(advanced.shape);

/** Port references must name a defined port. */
const checkPorts = (form: z.infer<typeof fullSpec>, ctx: z.RefinementCtx) => {
  const names = new Set(form.ports.map((p) => p.name));
  const check = (value: string[], path: (string | number)[]) => {
    const name = one(value, FIRST_PORT);
    if (name !== FIRST_PORT && !names.has(name)) {
      ctx.addIssue({
        code: 'custom',
        message: `Port ${name} does not exist`,
        path
      });
    }
  };
  for (const [i, h] of form.hosts.entries()) {
    for (const [j, p] of h.paths.entries()) {
      check(p.port, ['hosts', i, 'paths', j, 'port']);
    }
  }
  check(form.liveness.port, ['liveness', 'port']);
  check(form.readiness.port, ['readiness', 'port']);
};

/** Everything the settings of an existing app edit. */
export const settings = fullSpec.superRefine(checkPorts);

export type SettingsForm = FormValue<typeof settings>;

const rows = (values: Record<string, string> = {}) =>
  Object.entries(values).map(([key, value]) => ({ key, value }));
const toRecord = (entries: { key: string; value: string }[]) =>
  Object.fromEntries(entries.map((r) => [r.key.trim(), r.value]));
const unset = (value: string) => (value === '' ? undefined : value);
const nonEmpty = <T>(values: T[]) => (values.length > 0 ? values : undefined);
const claimValue = (claim?: { provider?: string | null } | null) =>
  claim ? (claim.provider ?? DEFAULT) : OFF;
const provider = (value: string) => (value === DEFAULT ? undefined : value);
/** Missing picks the default provider, null none. */
const fromChoice = (value?: string | null) =>
  value === null ? OFF : (value ?? DEFAULT);
const toChoice = (value: string[]) => {
  const selected = one(value, DEFAULT);
  // The API takes null for no provider
  // oxlint-disable-next-line unicorn/no-null
  return selected === OFF ? null : provider(selected);
};
const claim = <T extends object>(value: string[], rest: T) => {
  const selected = one(value, OFF);
  return selected === OFF
    ? undefined
    : { ...rest, provider: provider(selected) };
};

const probeForm = (p?: HttpProbe | null) =>
  p ? { enabled: true, path: p.path, port: [p.port ?? FIRST_PORT] } : noProbe;
const probeSpec = (p: SettingsForm['liveness']) =>
  p.enabled
    ? { path: p.path, port: unset(one(p.port, FIRST_PORT)) }
    : undefined;

/** Only the values that are set, `undefined` without any. */
const setValues = (values: Record<string, string>) => {
  const set = Object.entries(values).filter(([, v]) => v !== '');
  return set.length > 0 ? Object.fromEntries(set) : undefined;
};

const quantityText = (value: unknown) =>
  typeof value === 'string' || typeof value === 'number' ? String(value) : '';

const formatIntegrations = (spec: AppSpec) => ({
  clientIdKey: spec.oidc?.clientIdKey ?? '',
  clientSecretKey: spec.oidc?.clientSecretKey ?? '',
  database: [claimValue(spec.database)],
  databaseEnv: rows(spec.database?.env),
  egressPorts: (spec.network?.egressPorts ?? []).map(String),
  forwardAuth: spec.oidc?.forwardAuth ?? false,
  groups: spec.access?.groups ?? [],
  network: [claimValue(spec.network)],
  oidc: [claimValue(spec.oidc)],
  oidcGroups: spec.oidc?.groups ?? [],
  redirectPath: spec.oidc?.redirectPath ?? '',
  storage: [claimValue(spec.storage)],
  storageKeys: Object.fromEntries(
    STORAGE_KEYS.map((k) => [k.field, spec.storage?.keys?.[k.field] ?? ''])
  ),
  users: spec.access?.users ?? []
});

const formatHost = (h: Host) => ({
  cert: [fromChoice(h.cert)],
  dns: [fromChoice(h.dns)],
  host: h.host,
  paths: (h.paths ?? []).map((p) => ({
    path: p.path ?? '/',
    port: [p.port ?? FIRST_PORT]
  })),
  proxied: [typeof h.proxied === 'boolean' ? String(h.proxied) : INHERIT]
});

const formatConfig = (spec: AppSpec) => ({
  env: rows(spec.env),
  external: (spec.secrets?.external ?? []).map((e) => ({
    key: e.key,
    properties: e.properties ?? [],
    provider: [e.provider ?? DEFAULT]
  })),
  files: spec.files ?? [],
  generate: (spec.secrets?.generate ?? []).map((g) => ({
    key: g.key,
    length: g.length
  })),
  volumes: (spec.volumes ?? []).map((v) => ({
    accessMode: [v.accessMode ?? 'ReadWriteOnce'],
    mountPath: v.mountPath,
    name: v.name,
    size: v.size,
    storageClass: [v.storageClass ?? CLUSTER_DEFAULT]
  }))
});

const formatAdvanced = (spec: AppSpec) => ({
  args: spec.args ?? [],
  command: spec.command ?? [],
  imagePullSecrets: spec.imagePullSecrets ?? [],
  liveness: probeForm(spec.probes?.liveness),
  readiness: probeForm(spec.probes?.readiness),
  resources: {
    limitsCpu: quantityText(spec.resources?.limits?.cpu),
    limitsMemory: quantityText(spec.resources?.limits?.memory),
    requestsCpu: quantityText(spec.resources?.requests?.cpu),
    requestsMemory: quantityText(spec.resources?.requests?.memory)
  },
  secretFiles: spec.secrets?.files ?? []
});

export const formatData = (spec: AppSpec): SettingsForm => ({
  ...formatConfig(spec),
  ...formatIntegrations(spec),
  ...formatAdvanced(spec),
  hosts: (spec.hosts ?? []).map(formatHost),
  image: spec.image,
  ingress: [fromChoice(spec.ingress)],
  ports: spec.ports ?? [],
  replicas: spec.replicas ?? 1
});

export const reformatData = (form: SettingsForm): AppSpec => {
  const limits = setValues({
    cpu: form.resources.limitsCpu,
    memory: form.resources.limitsMemory
  });
  const requests = setValues({
    cpu: form.resources.requestsCpu,
    memory: form.resources.requestsMemory
  });
  return {
    access: { groups: form.groups, users: form.users },
    args: nonEmpty(form.args),
    command: nonEmpty(form.command),
    database: claim(form.database, {
      env: form.databaseEnv.length > 0 ? toRecord(form.databaseEnv) : undefined
    }),
    env: toRecord(form.env),
    files: form.files,
    hosts: form.hosts.map((h) => {
      const proxied = one(h.proxied, INHERIT);
      return {
        cert: toChoice(h.cert),
        dns: toChoice(h.dns),
        host: h.host,
        paths: h.paths.map((p) => ({
          path: p.path,
          port: unset(one(p.port, FIRST_PORT))
        })),
        proxied: proxied === INHERIT ? undefined : proxied === 'true'
      };
    }),
    image: form.image.trim(),
    imagePullSecrets: form.imagePullSecrets,
    ingress: toChoice(form.ingress),
    network: claim(form.network, {
      egressPorts: form.egressPorts.map(Number)
    }),
    oidc: claim(form.oidc, {
      clientIdKey: unset(form.clientIdKey),
      clientSecretKey: unset(form.clientSecretKey),
      forwardAuth: form.forwardAuth,
      groups: form.oidcGroups,
      redirectPath: unset(form.redirectPath)
    }),
    ports: form.ports,
    probes: {
      liveness: probeSpec(form.liveness),
      readiness: probeSpec(form.readiness)
    },
    replicas: form.replicas,
    resources: limits || requests ? { limits, requests } : undefined,
    secrets: {
      external: form.external.map((e) => ({
        key: e.key,
        properties: nonEmpty(e.properties),
        provider: provider(one(e.provider, DEFAULT))
      })),
      files: form.secretFiles,
      generate: form.generate.map((g) => ({
        key: g.key,
        length: g.length ?? undefined
      }))
    },
    storage: claim(form.storage, { keys: setValues(form.storageKeys) }),
    volumes: form.volumes.map((v) => ({
      accessMode: one(v.accessMode, 'ReadWriteOnce'),
      mountPath: v.mountPath,
      name: v.name,
      size: v.size,
      storageClass: unset(one(v.storageClass, CLUSTER_DEFAULT))
    }))
  };
};
