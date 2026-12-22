import type {
  AppSpec,
  ExternalSecretRef,
  GeneratedSecret,
  Host,
  Port,
  ProviderInfo,
  Volume
} from '#lib/client/index.ts';

/** Select value of a provider claim: off, the default provider or one by name. */
export const OFF = '';
export const DEFAULT = 'default';

/** The spec as the form edits it: lists as text lines, providers as select values. */
export interface SpecForm {
  image: string;
  replicas: number;
  command: string;
  ports: string;
  hosts: string;
  env: string;
  volumes: string;
  generate: string;
  external: string;
  ingress: string;
  database: string;
  storage: string;
  oidc: string;
  oidcGroups: string[];
  forwardAuth: boolean;
  network: string;
  egressPorts: string;
  users: string[];
  groups: string[];
  /** JSON of every spec field the form has no field for. */
  advanced: string;
}

const lines = (text: string) =>
  text
    .split('\n')
    .map((l) => l.trim())
    .filter((l) => l && !l.startsWith('#'));

/** `KEY=value` lines; the value may contain `=`. */
export const parseEnv = (text: string): Record<string, string> => {
  const env: Record<string, string> = {};
  for (const line of lines(text)) {
    const at = line.indexOf('=');
    if (at <= 0) {
      throw new Error(`"${line}" is not KEY=value`);
    }
    env[line.slice(0, at).trim()] = line.slice(at + 1);
  }
  return env;
};

export const formatEnv = (env: Record<string, string> = {}) =>
  Object.entries(env)
    .map(([k, v]) => `${k}=${v}`)
    .join('\n');

const number = (value: string, what: string) => {
  const n = Number(value);
  if (!Number.isInteger(n) || n <= 0) {
    throw new Error(`${what} "${value}" is no number`);
  }
  return n;
};

/** `name:port` lines. */
export const parsePorts = (text: string): Port[] =>
  lines(text).map((line) => {
    const [name, port] = line.split(':');
    if (!name || !port) {
      throw new Error(`"${line}" is not name:port`);
    }
    return { name: name.trim(), port: number(port.trim(), 'Port') };
  });

export const formatPorts = (ports: Port[] = []) =>
  ports.map((p) => `${p.name}:${p.port}`).join('\n');

/**
 * `host [/path[@port]...] [cert=name] [dns=name] [proxied=true|false]` lines. Without paths the
 * host routes `/` to the first port.
 */
export const parseHosts = (text: string): Host[] =>
  lines(text).map((line) => {
    const [host, ...tokens] = line.split(/\s+/);
    const entry: Host = { host };
    for (const token of tokens) {
      if (token.startsWith('/')) {
        const [path, port] = token.split('@');
        (entry.paths ??= []).push(port ? { path, port } : { path });
        continue;
      }
      const [key, value] = token.split('=');
      if (key === 'cert' && value) {
        entry.cert = value;
      } else if (key === 'dns' && value) {
        entry.dns = value;
      } else if (key === 'proxied' && (value === 'true' || value === 'false')) {
        entry.proxied = value === 'true';
      } else {
        throw new Error(`Unknown host option "${token}"`);
      }
    }
    return entry;
  });

export const formatHosts = (hosts: Host[] = []) =>
  hosts
    .map((h) =>
      [
        h.host,
        ...(h.paths ?? []).map((p) =>
          p.port ? `${p.path ?? '/'}@${p.port}` : (p.path ?? '/')
        ),
        h.cert ? `cert=${h.cert}` : '',
        h.dns ? `dns=${h.dns}` : '',
        h.proxied != null ? `proxied=${h.proxied}` : ''
      ]
        .filter(Boolean)
        .join(' ')
    )
    .join('\n');

/** `name:/mount/path:size` lines, e.g. `data:/data:1Gi`. */
export const parseVolumes = (text: string): Volume[] =>
  lines(text).map((line) => {
    const [name, mountPath, size] = line.split(':');
    if (!name || !mountPath?.startsWith('/') || !size) {
      throw new Error(`"${line}" is not name:/path:size`);
    }
    return { mountPath, name, size };
  });

export const formatVolumes = (volumes: Volume[] = []) =>
  volumes.map((v) => `${v.name}:${v.mountPath}:${v.size}`).join('\n');

/** `KEY` or `KEY:length` lines. */
export const parseGenerated = (text: string): GeneratedSecret[] =>
  lines(text).map((line) => {
    const [key, length] = line.split(':');
    return length ? { key, length: number(length, 'Length') } : { key };
  });

export const formatGenerated = (secrets: GeneratedSecret[] = []) =>
  secrets.map((s) => (s.length ? `${s.key}:${s.length}` : s.key)).join('\n');

/** `path/in/store [PROPERTY,...] [provider=name]` lines; without properties all keys are used. */
export const parseExternal = (text: string): ExternalSecretRef[] =>
  lines(text).map((line) => {
    const [key, ...tokens] = line.split(/\s+/);
    const ref: ExternalSecretRef = { key };
    for (const token of tokens) {
      if (token.startsWith('provider=')) {
        ref.provider = token.slice('provider='.length);
      } else {
        ref.properties = token.split(',').filter(Boolean);
      }
    }
    return ref;
  });

export const formatExternal = (refs: ExternalSecretRef[] = []) =>
  refs
    .map((r) =>
      [
        r.key,
        r.properties?.join(','),
        r.provider ? `provider=${r.provider}` : ''
      ]
        .filter(Boolean)
        .join(' ')
    )
    .join('\n');

export const parsePortList = (text: string): number[] =>
  text
    .split(/[\s,]+/)
    .filter(Boolean)
    .map((p) => number(p, 'Port'));

const claimValue = (claim?: { provider?: string | null } | null) =>
  claim ? (claim.provider ?? DEFAULT) : OFF;

const claim = <T extends object>(value: string, rest: T | undefined) =>
  value === OFF
    ? null
    : { ...rest, provider: value === DEFAULT ? null : value };

/** Fields of the spec the form edits; the rest goes to the advanced JSON. */
const MANAGED = [
  'image',
  'replicas',
  'command',
  'ports',
  'hosts',
  'env',
  'volumes',
  'ingress',
  'access'
] as const;

export const toForm = (spec: AppSpec): SpecForm => {
  const advanced: Record<string, unknown> = { ...spec };
  for (const key of MANAGED) {
    delete advanced[key];
  }
  const secrets = { ...spec.secrets };
  delete secrets.generate;
  delete secrets.external;
  advanced.secrets = secrets;
  const strip = (value: object | null | undefined, ...keys: string[]) => {
    if (!value) {
      return value;
    }
    const copy: Record<string, unknown> = { ...value };
    for (const key of ['provider', ...keys]) {
      delete copy[key];
    }
    return copy;
  };
  advanced.database = strip(spec.database);
  advanced.storage = strip(spec.storage);
  advanced.oidc = strip(spec.oidc, 'groups', 'forwardAuth');
  advanced.network = strip(spec.network, 'egressPorts');
  for (const [key, value] of Object.entries(advanced)) {
    const empty =
      value == null ||
      (Array.isArray(value) && value.length === 0) ||
      (typeof value === 'object' && Object.keys(value).length === 0);
    if (empty) {
      delete advanced[key];
    }
  }

  return {
    advanced: JSON.stringify(advanced, null, 2),
    command: (spec.command ?? []).join(' '),
    database: claimValue(spec.database),
    egressPorts: (spec.network?.egressPorts ?? []).join(', '),
    env: formatEnv(spec.env),
    external: formatExternal(spec.secrets?.external),
    forwardAuth: spec.oidc?.forwardAuth ?? false,
    generate: formatGenerated(spec.secrets?.generate),
    groups: spec.access?.groups ?? [],
    hosts: formatHosts(spec.hosts),
    image: spec.image,
    ingress: spec.ingress ?? DEFAULT,
    network: claimValue(spec.network),
    oidc: claimValue(spec.oidc),
    oidcGroups: spec.oidc?.groups ?? [],
    ports: formatPorts(spec.ports),
    replicas: spec.replicas ?? 1,
    storage: claimValue(spec.storage),
    users: spec.access?.users ?? [],
    volumes: formatVolumes(spec.volumes)
  };
};

/** The form as spec; throws an Error naming the bad field (`field`) and line. */
export const fromForm = (form: SpecForm): AppSpec => {
  const field = <T>(name: keyof SpecForm, parse: () => T): T => {
    try {
      return parse();
    } catch (error) {
      throw new FieldError(name, (error as Error).message);
    }
  };
  const advanced = field('advanced', () => {
    const value = JSON.parse(form.advanced.trim() || '{}');
    if (typeof value !== 'object' || Array.isArray(value) || value === null) {
      throw new Error('Advanced settings must be a JSON object');
    }
    return value as Partial<AppSpec>;
  });
  const command = form.command.trim().split(/\s+/).filter(Boolean);
  const oidc = claim(form.oidc, advanced.oidc ?? undefined);
  const network = claim(form.network, advanced.network ?? undefined);

  return {
    ...advanced,
    access: { groups: form.groups, users: form.users },
    command: command.length ? command : null,
    database: claim(form.database, advanced.database ?? undefined),
    env: field('env', () => parseEnv(form.env)),
    hosts: field('hosts', () => parseHosts(form.hosts)),
    image: form.image.trim(),
    ingress: form.ingress === DEFAULT ? null : form.ingress,
    network: network && {
      ...network,
      egressPorts: field('egressPorts', () => parsePortList(form.egressPorts))
    },
    oidc: oidc && {
      ...oidc,
      forwardAuth: form.forwardAuth,
      groups: form.oidcGroups
    },
    ports: field('ports', () => parsePorts(form.ports)),
    replicas: form.replicas,
    secrets: {
      ...advanced.secrets,
      external: field('external', () => parseExternal(form.external)),
      generate: field('generate', () => parseGenerated(form.generate))
    },
    storage: claim(form.storage, advanced.storage ?? undefined),
    volumes: field('volumes', () => parseVolumes(form.volumes))
  };
};

export class FieldError extends Error {
  constructor(
    public field: keyof SpecForm,
    message: string
  ) {
    super(message);
  }
}

/** Select options for a provider claim of the kind. */
export const providerOptions = (
  providers: ProviderInfo[],
  kind: string,
  optional = true
) => [
  ...(optional ? [{ label: 'Off', value: OFF }] : []),
  { label: 'Default provider', value: DEFAULT },
  ...providers
    .filter((p) => p.kind === kind)
    .map((p) => ({ label: `${p.name} (${p.variant})`, value: p.name }))
];

/**
 * Edit of the secret values: `KEY` keeps the stored value, `KEY=value` sets it, keys without
 * line are removed.
 */
export const parseSecretEdit = (
  text: string
): Record<string, string | null> => {
  const values: Record<string, string | null> = {};
  for (const line of lines(text)) {
    const at = line.indexOf('=');
    if (at === 0) {
      throw new Error(`"${line}" has no key`);
    }
    if (at === -1) {
      values[line] = null;
    } else {
      values[line.slice(0, at).trim()] = line.slice(at + 1);
    }
  }
  return values;
};
