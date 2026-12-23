import { describe, expect, it } from 'vitest';
import {
  CLUSTER_DEFAULT,
  DEFAULT,
  NO_PORT,
  OFF,
  ago,
  dnsProxy,
  portOptions,
  providerOptions,
  proxyOptions,
  secretEdit,
  storageClassOptions
} from '#routes/apps/spec.ts';
import {
  type SettingsForm,
  advancedStep,
  config,
  dataStep,
  formatData,
  loginStep,
  newHost,
  reformatData,
  routing,
  routingStep,
  secretValues,
  settings
} from '#routes/apps/schema.svelte.ts';
import type { AppSpec, ProviderInfo } from '#lib/client/index.ts';

const full: AppSpec = {
  access: { groups: ['g1'], users: ['u1'] },
  command: ['/bin/app', 'serve'],
  database: { env: { URL: 'x' } },
  env: { A: '1', B: 'x=y' },
  files: [{ content: 'hi', path: '/etc/a' }],
  hosts: [
    { host: 'a.example.com' },
    { cert: null, dns: null, host: 'c.example.com' },
    {
      cert: 'le',
      dns: 'cf',
      host: 'b.example.com',
      paths: [{ path: '/api', port: 'grpc' }, { path: '/' }],
      proxied: false
    }
  ],
  image: 'nginx:1',
  ingress: 'traefik',
  network: { egressPorts: [443, 587], provider: 'cilium' },
  oidc: {
    clientIdKey: 'ID',
    forwardAuth: true,
    groups: ['Admins'],
    redirectPath: '/cb',
    users: ['b@example.com']
  },
  ports: [
    { name: 'http', port: 80 },
    { name: 'grpc', port: 9000 }
  ],
  probes: { readiness: { path: '/health' } },
  replicas: 2,
  secrets: {
    external: [
      { key: 'apps/a' },
      { key: 'apps/b', properties: ['X', 'Y'], provider: 'vault' }
    ],
    generate: [{ key: 'SECRET' }, { key: 'LONG', length: 64 }]
  },
  volumes: [
    { mountPath: '/data', name: 'data', size: '1Gi' },
    { mountPath: '/cache', name: 'cache', size: '2Gi', storageClass: 'fast' }
  ]
};

/** Drops undefined fields, as JSON does on the way to the API. */
const json = (value: unknown): unknown =>
  // oxlint-disable-next-line unicorn/prefer-structured-clone
  JSON.parse(JSON.stringify(value));

const errors = (form: unknown) => {
  const result = settings.safeParse(form);
  return result.success
    ? []
    : result.error.issues.map((i) => `${i.path.join('.')}: ${i.message}`);
};

describe('settings mapping', () => {
  it('keeps every field on a round trip', () => {
    const roundTrip = reformatData(formatData(full));
    expect(json(roundTrip)).toEqual({
      ...full,
      files: full.files,
      hosts: [
        { host: 'a.example.com', paths: [] },
        { cert: null, dns: null, host: 'c.example.com', paths: [] },
        {
          cert: 'le',
          dns: 'cf',
          host: 'b.example.com',
          // The form names the first port the API would pick
          paths: [
            { path: '/api', port: 'grpc' },
            { path: '/', port: 'http' }
          ],
          proxied: false
        }
      ],
      imagePullSecrets: [],
      probes: { readiness: { path: '/health', port: 'http' } },
      secrets: {
        ...full.secrets,
        external: [
          { key: 'apps/a' },
          { key: 'apps/b', properties: ['X', 'Y'], provider: 'vault' }
        ]
      },
      volumes: [
        {
          accessMode: 'ReadWriteOnce',
          mountPath: '/data',
          name: 'data',
          size: '1Gi'
        },
        {
          accessMode: 'ReadWriteOnce',
          mountPath: '/cache',
          name: 'cache',
          size: '2Gi',
          storageClass: 'fast'
        }
      ]
    });
  });

  it('maps a minimal spec to off claims and defaults', () => {
    const form = formatData({ image: 'nginx' });
    expect(form.database).toEqual([OFF]);
    expect(form.ingress).toEqual([DEFAULT]);
    expect(form.liveness).toEqual({
      enabled: false,
      path: '/',
      port: [NO_PORT]
    });
    expect(
      formatData({ image: 'x', ports: [{ name: 'web', port: 80 }] }).liveness
        .port
    ).toEqual(['web']);
    const spec = reformatData(form);
    expect(spec.database).toBeUndefined();
    expect(spec.ingress).toBeUndefined();
    expect(spec.command).toBeUndefined();
    expect(spec.resources).toBeUndefined();
    expect(spec.probes).toEqual({ liveness: undefined, readiness: undefined });
  });

  it('turns claims on with the default or a named provider', () => {
    const form = formatData({ image: 'x' });
    const spec = reformatData({
      ...form,
      database: [DEFAULT],
      databaseEnv: [{ key: 'URL', value: 'tpl' }],
      storage: ['garage'],
      storageKeys: { accessKeyIdKey: 'KEY', regionKey: '' }
    });
    expect(spec.database).toEqual({ env: { URL: 'tpl' }, provider: undefined });
    expect(spec.storage).toEqual({
      keys: { accessKeyIdKey: 'KEY' },
      provider: 'garage'
    });
  });

  it('keeps only the set resources', () => {
    const form = formatData({ image: 'x' });
    const spec = reformatData({
      ...form,
      resources: { ...form.resources, limitsMemory: '512Mi' }
    });
    expect(spec.resources).toEqual({
      limits: { memory: '512Mi' },
      requests: undefined
    });
  });

  it('maps no provider to null and the default to a missing field', () => {
    const form = formatData({
      hosts: [{ cert: null, dns: null, host: 'a.b' }, { host: 'c.d' }],
      image: 'x'
    });
    expect(formatData({ image: 'x', ingress: null }).ingress).toEqual([OFF]);
    expect(form.hosts[0].cert).toEqual([OFF]);
    expect(form.hosts[0].dns).toEqual([OFF]);
    expect(form.hosts[1].cert).toEqual([DEFAULT]);
    const spec = reformatData(form);
    expect(reformatData({ ...form, ingress: [OFF] }).ingress).toBeNull();
    expect(spec.hosts?.[0]).toMatchObject({ cert: null, dns: null });
    expect(json(spec.hosts?.[1])).toEqual({ host: 'c.d', paths: [] });
  });

  it('maps the proxy choice', () => {
    const form = formatData({ hosts: [{ host: 'a.b' }], image: 'x' });
    const proxied = (value: string) =>
      reformatData({ ...form, hosts: [{ ...form.hosts[0], proxied: [value] }] })
        .hosts?.[0].proxied;
    expect(proxied('')).toBeUndefined();
    expect(proxied('true')).toBe(true);
    expect(proxied('false')).toBe(false);
  });
});

describe('settings validation', () => {
  it('accepts a full spec', () => {
    expect(errors(formatData(full))).toEqual([]);
  });

  it('names duplicate rows', () => {
    const form = formatData(full);
    expect(
      errors({
        ...form,
        env: [
          { key: 'A', value: '1' },
          { key: 'A', value: '2' }
        ],
        ports: [...form.ports, { name: 'http', port: 81 }]
      })
    ).toEqual([
      'ports.2.name: Name is used twice',
      'env.1.key: Key is used twice'
    ]);
  });

  it('rejects references to missing ports', () => {
    const form = formatData(full);
    expect(errors({ ...form, ports: [{ name: 'http', port: 80 }] })).toEqual([
      'hosts.2.paths.0.port: Port grpc does not exist'
    ]);
  });

  it('checks paths, hosts and sizes', () => {
    const form = formatData(full);
    expect(
      errors({
        ...form,
        files: [{ content: '', path: 'relative' }],
        hosts: [{ ...form.hosts[0], host: 'not a host' }],
        volumes: [{ ...form.volumes[0], size: 'big' }]
      })
    ).toEqual([
      'files.0.path: Must start with /',
      'volumes.0.size: Like 500m, 1, 256Mi or 1Gi',
      'hosts.0.host: A domain name like app.example.com'
    ]);
  });

  it('requires values of new secrets', () => {
    const result = secretValues.safeParse({
      secrets: [{ key: 'A', value: '' }]
    });
    expect(result.success).toBe(false);
  });
});

describe('hidden fields', () => {
  const base = () => formatData(full);

  it('needs a kind of login and a callback for the own login', () => {
    const form = base();
    expect(form.appLogin).toBe(true);
    expect(errors({ ...form, appLogin: false, forwardAuth: false })).toContain(
      'oidc: Turn on at least one kind of login'
    );
    expect(errors({ ...form, redirectPath: 'cb' })).toContain(
      'redirectPath: Must start with /'
    );
    // Users alone are enough
    const users = { ...form, oidcGroups: [] };
    expect(errors(users)).toEqual([]);
    expect(errors({ ...users, oidcUsers: [] })).toContain(
      'oidcGroups: Add at least one user or group'
    );
    // Forward auth alone ignores and drops the own login settings
    const forward = { ...form, appLogin: false, redirectPath: 'cb' };
    expect(errors(forward)).toEqual([]);
    expect(reformatData(forward).oidc).toEqual({
      forwardAuth: true,
      groups: ['Admins'],
      users: ['b@example.com']
    });
    expect(errors({ ...form, appLogin: false, oidc: [OFF] })).toEqual([]);
    // Turning OIDC on later starts with forward auth
    expect(formatData({ image: 'x' }).forwardAuth).toBe(true);
    expect(loginStep.parse({}).forwardAuth).toBe(true);
  });

  it('sends empty access from the create flow without access fields', () => {
    const { groups: _g, users: _u, ...form } = base();
    expect(reformatData(form as SettingsForm).access).toEqual({
      groups: [],
      users: []
    });
  });

  it('does not check database variables without a database', () => {
    const rows = [{ key: '', value: '' }];
    expect(errors({ ...base(), database: [OFF], databaseEnv: rows })).toEqual(
      []
    );
    expect(
      errors({ ...base(), database: [DEFAULT], databaseEnv: rows })
    ).toEqual([
      'databaseEnv.0.key: Letters, digits and _ . - only',
      'databaseEnv.0.value: Required'
    ]);
    expect(
      dataStep.safeParse({ database: [OFF], databaseEnv: rows }).success
    ).toBe(true);
  });

  it('does not check the probe of a probe that is off', () => {
    const off = { enabled: false, path: 'bad', port: [NO_PORT] };
    expect(errors({ ...base(), liveness: off })).toEqual([]);
    expect(errors({ ...base(), liveness: { ...off, enabled: true } })).toEqual([
      'liveness.port: Choose a port',
      'liveness.path: Must start with /'
    ]);
    expect(advancedStep.safeParse({ liveness: off }).success).toBe(true);
  });

  it('does not check or send hosts without an ingress provider', () => {
    const hosts = [newHost()];
    expect(errors({ ...base(), hosts, ingress: [OFF] })).toEqual([]);
    expect(errors({ ...base(), hosts, ingress: [DEFAULT] })).toContain(
      'hosts.0.host: A domain name like app.example.com'
    );
    expect(routingStep.safeParse({ hosts, ingress: [OFF] }).success).toBe(true);
    expect(reformatData({ ...base(), hosts, ingress: [OFF] }).hosts).toEqual(
      []
    );
  });

  it('starts the create flow with one host', () => {
    expect(routing.parse({}).hosts).toEqual([newHost()]);
  });
});

describe('helpers', () => {
  it('keeps stored secrets for empty values', () => {
    expect(
      secretEdit([
        { key: ' A ', value: '' },
        { key: 'B', value: 'new' }
      ])
    ).toEqual({ A: null, B: 'new' });
  });

  it('lists providers of the kind with off and default', () => {
    const providers = [
      { kind: 'CertProvider', name: 'le', variant: 'certManager' },
      { kind: 'DnsProvider', name: 'cf', variant: 'externalDns' }
    ] as ProviderInfo[];
    expect(
      providerOptions(providers, 'CertProvider').map((o) => o.value)
    ).toEqual([OFF, DEFAULT, 'le']);
    expect(providerOptions(providers, 'CertProvider', false)).toHaveLength(2);
  });

  it('lists no provider first, named None', () => {
    expect(providerOptions([], 'CertProvider')[0]).toEqual({
      label: 'None',
      value: OFF
    });
  });

  it('names the default provider of the kind', () => {
    const providers = [
      { default: true, kind: 'CertProvider', name: 'cf' },
      { default: true, kind: 'DnsProvider', name: 'dns' },
      { default: false, kind: 'CertProvider', name: 'le' }
    ] as ProviderInfo[];
    expect(providerOptions(providers, 'CertProvider')[1].label).toBe(
      'Default (cf)'
    );
    expect(providerOptions([], 'CertProvider')[1].label).toBe(
      'Default (none set)'
    );
  });

  it('names the proxy default of the chosen DNS provider', () => {
    const providers = [
      { default: true, kind: 'DnsProvider', name: 'cf', proxied: true },
      { default: false, kind: 'DnsProvider', name: 'off', proxied: false },
      { default: false, kind: 'DnsProvider', name: 'plain' }
    ] as ProviderInfo[];
    expect(proxyOptions(providers, DEFAULT)[0].label).toBe(
      'Provider default (proxied)'
    );
    expect(proxyOptions(providers, 'off')[0].label).toBe(
      'Provider default (not proxied)'
    );
    expect(proxyOptions(providers, 'plain')[0].label).toBe('Provider default');
  });

  it('knows which DNS choice offers a proxy setting', () => {
    const providers = [
      { default: true, kind: 'DnsProvider', name: 'cf', proxy: true },
      { default: false, kind: 'DnsProvider', name: 'plain', proxy: false },
      { default: false, kind: 'CertProvider', name: 'le', proxy: true }
    ] as ProviderInfo[];
    expect(dnsProxy(providers, DEFAULT)).toBe(true);
    expect(dnsProxy(providers, 'cf')).toBe(true);
    expect(dnsProxy(providers, 'plain')).toBe(false);
    expect(dnsProxy(providers, OFF)).toBe(false);
    expect(dnsProxy(providers, 'le')).toBe(false);
    expect(dnsProxy(providers.slice(1), DEFAULT)).toBe(false);
  });

  it('offers the cluster default storage class first', () => {
    expect(
      storageClassOptions([
        { default: false, name: 'fast' },
        { default: true, name: 'local-path' }
      ])
    ).toEqual([
      { label: 'Cluster default (local-path)', value: CLUSTER_DEFAULT },
      { label: 'fast', value: 'fast' },
      { label: 'local-path', value: 'local-path' }
    ]);
    expect(storageClassOptions([])[0].label).toBe('Cluster default');
  });

  it('lists the named ports', () => {
    expect(
      portOptions([
        { name: 'http', port: 80 },
        { name: '', port: 81 }
      ])
    ).toEqual([{ label: 'http (80)', value: 'http' }]);
  });
});

describe('ago', () => {
  const now = Date.parse('2026-01-02T12:00:00Z');

  it('names the largest whole unit', () => {
    expect(ago('2026-01-02T11:59:30Z', now)).toBe('just now');
    expect(ago('2026-01-02T11:55:00Z', now)).toBe('5 minutes ago');
    expect(ago('2026-01-02T10:00:00Z', now)).toBe('2 hours ago');
    expect(ago('2026-01-01T12:00:00Z', now)).toBe('yesterday');
    expect(ago('2025-12-29T12:00:00Z', now)).toBe('4 days ago');
  });
});

describe('generated secrets', () => {
  const parse = (length: number) =>
    config.safeParse({
      env: [],
      external: [],
      files: [],
      generate: [{ key: 'SECRET', length }]
    }).success;

  it('needs at least 16 characters', () => {
    expect(parse(15)).toBe(false);
    expect(parse(16)).toBe(true);
    expect(parse(256)).toBe(true);
    expect(parse(257)).toBe(false);
  });
});
