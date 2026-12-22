import type { ProviderInfo, StorageClassInfo } from '#lib/client/index.ts';

/** Select value of a provider claim: off, the default provider or one by name. */
export const OFF = '';
export const DEFAULT = 'default';

/** Select value of a port reference: the first port of the app. */
/** A port select without a choice yet, only when no port is defined. */
export const NO_PORT = '';

/** Select value of a tri-state switch: keep the provider setting. */
export const INHERIT = '';

/** Key names the integrations inject unless the app overrides them. */
export const DATABASE_DEFAULT_ENV = 'DATABASE_URL';
export const STORAGE_KEYS = [
  { default: 'S3_ACCESS_KEY', field: 'accessKeyIdKey', label: 'Access key' },
  {
    default: 'S3_SECRET_KEY',
    field: 'secretAccessKeyKey',
    label: 'Secret key'
  },
  { default: 'S3_REGION', field: 'regionKey', label: 'Region' },
  { default: 'S3_HOST', field: 'endpointKey', label: 'Endpoint' },
  { default: 'S3_HOST_PORT', field: 'hostKey', label: 'Host and port' },
  { default: 'S3_SCHEME', field: 'schemeKey', label: 'Scheme' },
  { default: 'S3_BUCKET', field: 'bucketNameKey', label: 'Bucket' }
] as const;
export const OIDC_DEFAULT_KEYS = {
  clientIdKey: 'OIDC_CLIENT_ID',
  clientSecretKey: 'OIDC_CLIENT_SECRET'
};

export const errorMessage = (error: unknown) =>
  error instanceof Error ? error.message : String(error);

/** Select options for a provider claim of the kind. */
export const providerOptions = (
  providers: ProviderInfo[],
  kind: string,
  optional = true
) => [
  ...(optional ? [{ label: 'None', value: OFF }] : []),
  {
    // Name the default, so the user does not guess what it is
    label: `Default (${providers.find((p) => p.kind === kind && p.default)?.name ?? 'none set'})`,
    value: DEFAULT
  },
  ...providers
    .filter((p) => p.kind === kind)
    .map((p) => ({ label: `${p.name} (${p.variant})`, value: p.name }))
];

/** Whether the DNS provider chosen in a select lets the app pick the proxy setting. */
const pickedDns = (providers: ProviderInfo[], choice: string) => {
  const dns = providers.filter((p) => p.kind === 'DnsProvider');
  return choice === DEFAULT
    ? dns.find((p) => p.default)
    : dns.find((p) => p.name === choice);
};

export const dnsProxy = (providers: ProviderInfo[], choice: string) =>
  pickedDns(providers, choice)?.proxy ?? false;

/** Select options for the proxy setting of a host, the default names the setting of the provider. */
export const proxyOptions = (providers: ProviderInfo[], choice: string) => {
  const proxied = pickedDns(providers, choice)?.proxied;
  let setting = '';
  if (typeof proxied === 'boolean') {
    setting = proxied ? ' (proxied)' : ' (not proxied)';
  }
  return [
    { label: `Provider default${setting}`, value: INHERIT },
    { label: 'Proxied', value: 'true' },
    { label: 'Not proxied', value: 'false' }
  ];
};

/** Volumes without a storage class use the default one of the cluster. */
export const CLUSTER_DEFAULT = '';

/** Select options for the storage class of a volume, the cluster default first. */
export const storageClassOptions = (classes: StorageClassInfo[]) => {
  const fallback = classes.find((c) => c.default);
  return [
    {
      label: fallback
        ? `Cluster default (${fallback.name})`
        : 'Cluster default',
      value: CLUSTER_DEFAULT
    },
    ...classes.map((c) => ({ label: c.name, value: c.name }))
  ];
};

/** Select options for a port reference. */
export const portOptions = (ports: { name: string; port: number }[]) =>
  ports
    .filter((p) => p.name)
    .map((p) => ({ label: `${p.name} (${p.port})`, value: p.name }));

/**
 * Edit of the secret values: an empty value keeps the stored one, a missing key is removed. The
 * API takes `null` for kept values.
 */
export const secretEdit = (
  rows: { key: string; value: string }[]
): Record<string, string | null> => {
  const values: Record<string, string | null> = {};
  for (const row of rows) {
    // The API keeps the stored value for null
    // oxlint-disable-next-line unicorn/no-null
    values[row.key.trim()] = row.value === '' ? null : row.value;
  }
  return values;
};

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ['day', 86_400],
  ['hour', 3600],
  ['minute', 60]
];

/** How long ago an ISO time was, e.g. `5 minutes ago`; `just now` under a minute. */
export const ago = (time: string | Date, now = Date.now()) => {
  const seconds = Math.round((now - new Date(time).getTime()) / 1000);
  const format = new Intl.RelativeTimeFormat('en', { numeric: 'auto' });
  for (const [unit, size] of UNITS) {
    if (seconds >= size) {
      return format.format(-Math.floor(seconds / size), unit);
    }
  }
  return 'just now';
};
