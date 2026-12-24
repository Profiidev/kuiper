import z from 'zod';
import type { FormValue } from '@profidev/pleiades/components/form/types';
import type { AppSpec, Host, HttpProbe } from '#lib/client/index.ts';
import {
  CLUSTER_DEFAULT,
  DEFAULT,
  INHERIT,
  NO_PORT,
  OFF,
  STORAGE_KEYS
} from './spec';

export const dnsName = z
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
const hostPath = z.object({ path: absolutePath, port: select(NO_PORT) });

const host = z.object({
  cert: select(DEFAULT),
  dns: select(DEFAULT),
  host: hostName,
  paths: list(hostPath, 'path', 'Path'),
  proxied: select(INHERIT)
});

const noProbe = { enabled: false, path: '/', port: [NO_PORT] };
// The path is only checked while the probe is on, see `checkProbes`
const probe = z
  .object({
    enabled: z.boolean(),
    path: z.string().trim(),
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

/** A host routing `/` to the first port, `RoutingFields` fills in the port. */
export const newHost = () => ({
  cert: [DEFAULT],
  dns: [DEFAULT],
  host: '',
  paths: [{ path: '/', port: [NO_PORT] }],
  proxied: [INHERIT]
});

const loosePath = z.object({ path: z.string(), port: select(NO_PORT) });

// Hosts are only checked while an ingress provider is chosen, see `checkRouting`
const looseHost = z.object({
  cert: select(DEFAULT),
  dns: select(DEFAULT),
  host: z.string(),
  paths: z.array(loosePath),
  proxied: select(INHERIT)
});

export const routing = z.object({
  // Most apps are web apps, so the form starts with one host
  hosts: z.array(looseHost).default(() => [newHost()]),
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
  length: z.number().int().min(16).max(256).nullish()
});

export const config = z.object({
  env: list(keyValue, 'key', 'Key'),
  external: list(external),
  files: list(file, 'path', 'Path'),
  generate: list(generated, 'key', 'Key')
});

/** The create flow edits the config in two steps. */
export const configStep = config.pick({ env: true, files: true });

/** Secret values of a new app, every value is required. */
export const secretValues = z.object({
  secrets: list(requiredKeyValue, 'key', 'Key')
});

export const secretsStep = config
  .pick({ external: true, generate: true })
  .extend(secretValues.shape);

const volume = z.object({
  accessMode: z.array(z.string()),
  mountPath: absolutePath,
  name: dnsName,
  size: quantity.min(1, 'Required'),
  storageClass: select(CLUSTER_DEFAULT)
});

export const storage = z.object({ volumes: list(volume, 'name', 'Name') });

const looseKeyValue = z.object({ key: z.string(), value: z.string() });

export const data = z.object({
  database: select(OFF),
  // Only checked while a database is chosen, see `checkData`
  databaseEnv: z.array(looseKeyValue).default([]),
  storage: select(OFF),
  storageKeys: z.record(z.string(), z.string()).default({})
});

export const login = z.object({
  // Form only: the app has its own login, a redirect path is set
  appLogin: z.boolean().default(false),
  clientIdKey: z.string().trim().default(''),
  clientSecretKey: z.string().trim().default(''),
  egressPorts: z.array(z.string()).default([]),
  // On by default, it needs no further settings
  forwardAuth: z.boolean().default(true),
  network: select(OFF),
  oidc: select(OFF),
  oidcGroups: z.array(z.string()).default([]),
  oidcUsers: z.array(z.string()).default([]),
  redirectPath: z.string().trim().default('')
});

/** Only in the settings, a new app is accessible to its creator. */
export const access = z.object({
  groups: z.array(z.string()).default([]),
  users: z.array(z.string()).default([])
});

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
    .default(noResources)
});

const fullSpec = app
  .extend(routing.shape)
  .extend(config.shape)
  .extend(storage.shape)
  .extend(data.shape)
  .extend(login.shape)
  .extend(access.shape)
  .extend(advanced.shape);

/** Reports the issues of `schema` for `value` at `path`. */
const checkAt = (
  schema: z.ZodType,
  value: unknown,
  path: PropertyKey[],
  ctx: z.RefinementCtx
) => {
  for (const issue of schema.safeParse(value).error?.issues ?? []) {
    ctx.addIssue({
      code: 'custom',
      message: issue.message,
      path: [...path, ...issue.path]
    });
  }
};

const exposed = (form: { ingress: string[] }) =>
  one(form.ingress, DEFAULT) !== OFF;

/** Hosts only count with an ingress provider, hidden fields must not block. */
const checkRouting = (form: z.infer<typeof routing>, ctx: z.RefinementCtx) => {
  if (exposed(form)) {
    checkAt(list(host, 'host', 'Host'), form.hosts, ['hosts'], ctx);
  }
};

/** Settings of an integration only count while it is on. */
const checkData = (form: z.infer<typeof data>, ctx: z.RefinementCtx) => {
  if (one(form.database, OFF) !== OFF) {
    checkAt(
      list(requiredKeyValue, 'key', 'Key'),
      form.databaseEnv,
      ['databaseEnv'],
      ctx
    );
  }
};

/** A chosen OIDC provider needs a login, the app's own one needs its callback. */
const checkLogin = (form: z.infer<typeof login>, ctx: z.RefinementCtx) => {
  if (one(form.oidc, OFF) === OFF) {
    return;
  }
  if (!form.forwardAuth && !form.appLogin) {
    ctx.addIssue({
      code: 'custom',
      message: 'Turn on at least one kind of login',
      // Shortcut: Pleiades FormSwitch shows errors beside the switch, move to it once fixed
      path: ['oidc']
    });
  }
  if (form.appLogin) {
    checkAt(absolutePath, form.redirectPath, ['redirectPath'], ctx);
  }
  // Only these users and members of these groups can log in
  if (form.oidcGroups.length === 0 && form.oidcUsers.length === 0) {
    ctx.addIssue({
      code: 'custom',
      message: 'Add at least one user or group',
      path: ['oidcGroups']
    });
  }
};

/** Same for probes that are off. */
const checkProbes = (form: z.infer<typeof advanced>, ctx: z.RefinementCtx) => {
  for (const name of ['liveness', 'readiness'] as const) {
    if (form[name].enabled) {
      checkAt(absolutePath, form[name].path, [name, 'path'], ctx);
    }
  }
};

export const routingStep = routing.superRefine(checkRouting);
export const dataStep = data.superRefine(checkData);
export const loginStep = login.superRefine(checkLogin);
export const advancedStep = advanced.superRefine(checkProbes);

/** Port references must name a defined port. */
const checkPorts = (form: z.infer<typeof fullSpec>, ctx: z.RefinementCtx) => {
  const names = new Set(form.ports.map((p) => p.name));
  const check = (value: string[], path: (string | number)[]) => {
    const name = one(value, NO_PORT);
    if (name === NO_PORT) {
      ctx.addIssue({ code: 'custom', message: 'Choose a port', path });
    } else if (!names.has(name)) {
      ctx.addIssue({
        code: 'custom',
        message: `Port ${name} does not exist`,
        path
      });
    }
  };
  for (const [i, h] of exposed(form) ? form.hosts.entries() : []) {
    for (const [j, p] of h.paths.entries()) {
      check(p.port, ['hosts', i, 'paths', j, 'port']);
    }
  }
  for (const name of ['liveness', 'readiness'] as const) {
    if (form[name].enabled) {
      check(form[name].port, [name, 'port']);
    }
  }
};

const checked = <T extends typeof fullSpec>(schema: T) =>
  schema
    .superRefine(checkPorts)
    .superRefine(checkRouting)
    .superRefine(checkData)
    .superRefine(checkLogin)
    .superRefine(checkProbes);

/** Everything the settings of an existing app edit. */
export const settings = checked(fullSpec);

export type SettingsForm = FormValue<typeof settings>;

/** Rows of the write only secret values: a new key needs a value, a stored one keeps it when empty. */
const storedSecrets = (stored: string[]) =>
  z
    .array(
      z.object({
        key: z
          .string()
          .trim()
          .regex(
            /^[A-Za-z_][A-Za-z0-9_.-]*$/,
            'Letters, digits and _ . - only'
          ),
        value: z.string()
      })
    )
    .superRefine(unique('key', 'Key'))
    .superRefine((rows, ctx) => {
      for (const [i, row] of rows.entries()) {
        if (row.value === '' && !stored.includes(row.key.trim())) {
          ctx.addIssue({
            code: 'custom',
            message: 'Required for a new key',
            path: [i, 'value']
          });
        }
      }
    })
    .default([]);

/** The settings plus the secret values, edited together in the secrets section. */
export const settingsWithSecrets = (stored: string[]) =>
  checked(fullSpec.extend({ secrets: storedSecrets(stored) }));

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

const probeForm = (first: string, p?: HttpProbe | null) =>
  p
    ? { enabled: true, path: p.path, port: [p.port ?? first] }
    : { ...noProbe, port: [first] };
const probeSpec = (p: SettingsForm['liveness']) =>
  p.enabled ? { path: p.path, port: unset(one(p.port, NO_PORT)) } : undefined;

/** Only the values that are set, `undefined` without any. */
const setValues = (values: Record<string, string>) => {
  const set = Object.entries(values).filter(([, v]) => v !== '');
  return set.length > 0 ? Object.fromEntries(set) : undefined;
};

const quantityText = (value: unknown) =>
  typeof value === 'string' || typeof value === 'number' ? String(value) : '';

const formatOidc = (oidc: AppSpec['oidc']) => ({
  appLogin: Boolean(oidc?.redirectPath),
  clientIdKey: oidc?.clientIdKey ?? '',
  clientSecretKey: oidc?.clientSecretKey ?? '',
  forwardAuth: oidc ? (oidc.forwardAuth ?? false) : true,
  oidc: [claimValue(oidc)],
  oidcGroups: oidc?.groups ?? [],
  oidcUsers: oidc?.users ?? [],
  redirectPath: oidc?.redirectPath ?? ''
});

const formatIntegrations = (spec: AppSpec) => ({
  ...formatOidc(spec.oidc),
  database: [claimValue(spec.database)],
  databaseEnv: rows(spec.database?.env),
  egressPorts: (spec.network?.egressPorts ?? []).map(String),
  groups: spec.access?.groups ?? [],
  network: [claimValue(spec.network)],
  storage: [claimValue(spec.storage)],
  storageKeys: Object.fromEntries(
    STORAGE_KEYS.map((k) => [k.field, spec.storage?.keys?.[k.field] ?? ''])
  ),
  users: spec.access?.users ?? []
});

const formatHost = (first: string) => (h: Host) => ({
  cert: [fromChoice(h.cert)],
  dns: [fromChoice(h.dns)],
  host: h.host,
  paths: (h.paths ?? []).map((p) => ({
    path: p.path ?? '/',
    port: [p.port ?? first]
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

/** The API routes to the first port when none is named, the form names it. */
const firstPort = (spec: AppSpec) => spec.ports?.[0]?.name ?? NO_PORT;

const formatAdvanced = (spec: AppSpec) => ({
  args: spec.args ?? [],
  command: spec.command ?? [],
  imagePullSecrets: spec.imagePullSecrets ?? [],
  liveness: probeForm(firstPort(spec), spec.probes?.liveness),
  readiness: probeForm(firstPort(spec), spec.probes?.readiness),
  resources: {
    limitsCpu: quantityText(spec.resources?.limits?.cpu),
    limitsMemory: quantityText(spec.resources?.limits?.memory),
    requestsCpu: quantityText(spec.resources?.requests?.cpu),
    requestsMemory: quantityText(spec.resources?.requests?.memory)
  }
});

export const formatData = (spec: AppSpec): SettingsForm => ({
  ...formatConfig(spec),
  ...formatIntegrations(spec),
  ...formatAdvanced(spec),
  hosts: (spec.hosts ?? []).map(formatHost(firstPort(spec))),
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
    access: { groups: form.groups ?? [], users: form.users ?? [] },
    args: nonEmpty(form.args),
    command: nonEmpty(form.command),
    database: claim(form.database, {
      env: form.databaseEnv.length > 0 ? toRecord(form.databaseEnv) : undefined
    }),
    env: toRecord(form.env),
    files: form.files,
    // Without an ingress provider the hosts are hidden and not checked, so not sent
    hosts: (exposed(form) ? form.hosts : []).map((h) => {
      const proxied = one(h.proxied, INHERIT);
      return {
        cert: toChoice(h.cert),
        dns: toChoice(h.dns),
        host: h.host,
        paths: h.paths.map((p) => ({
          path: p.path,
          port: unset(one(p.port, NO_PORT))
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
      clientIdKey: form.appLogin ? unset(form.clientIdKey) : undefined,
      clientSecretKey: form.appLogin ? unset(form.clientSecretKey) : undefined,
      forwardAuth: form.forwardAuth,
      groups: form.oidcGroups,
      redirectPath: form.appLogin ? unset(form.redirectPath) : undefined,
      users: form.oidcUsers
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
