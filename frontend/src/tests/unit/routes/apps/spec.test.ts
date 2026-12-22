import { describe, expect, it } from 'vitest';
import type { FieldError } from '#routes/apps/spec.ts';
import {
  DEFAULT,
  OFF,
  formatHosts,
  fromForm,
  parseEnv,
  parseExternal,
  parseGenerated,
  parseHosts,
  parsePortList,
  parsePorts,
  parseSecretEdit,
  parseVolumes,
  providerOptions,
  toForm
} from '#routes/apps/spec.ts';
import type { AppSpec, ProviderInfo } from '#lib/client/index.ts';

const full: AppSpec = {
  access: { groups: ['g1'], users: ['u1'] },
  command: ['/bin/app', 'serve'],
  database: { env: { URL: 'x' }, provider: null },
  env: { A: '1', B: 'x=y' },
  files: [{ content: 'hi', path: '/etc/a' }],
  hosts: [
    { host: 'a.example.com' },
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
    forwardAuth: true,
    groups: ['Admins'],
    provider: null,
    redirectPath: '/cb'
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
    files: [{ key: 'CERT', path: '/etc/cert' }],
    generate: [{ key: 'SECRET' }, { key: 'LONG', length: 64 }]
  },
  storage: null,
  volumes: [{ mountPath: '/data', name: 'data', size: '1Gi' }]
};

describe('line parsers', () => {
  it('parses env lines, keeping = in values and skipping comments', () => {
    expect(parseEnv('A=1\n\n# note\nB = x=y\n')).toEqual({ A: '1', B: ' x=y' });
    expect(() => parseEnv('NOVALUE')).toThrow('NOVALUE');
    expect(() => parseEnv('=x')).toThrow();
  });

  it('parses ports', () => {
    expect(parsePorts('http:80\n grpc : 9000')).toEqual([
      { name: 'http', port: 80 },
      { name: 'grpc', port: 9000 }
    ]);
    expect(() => parsePorts('http')).toThrow('name:port');
    expect(() => parsePorts('http:abc')).toThrow('abc');
    expect(() => parsePorts('http:-1')).toThrow();
  });

  it('parses hosts with paths and options', () => {
    expect(
      parseHosts('a.com\nb.com /api@grpc / cert=le dns=cf proxied=false')
    ).toEqual([
      { host: 'a.com' },
      {
        cert: 'le',
        dns: 'cf',
        host: 'b.com',
        paths: [{ path: '/api', port: 'grpc' }, { path: '/' }],
        proxied: false
      }
    ]);
    expect(() => parseHosts('a.com proxied=maybe')).toThrow('proxied=maybe');
    expect(() => parseHosts('a.com other=1')).toThrow();
  });

  it('formats hosts back to the same lines', () => {
    const text = 'a.com\nb.com /api@grpc / cert=le dns=cf proxied=false';
    expect(formatHosts(parseHosts(text))).toBe(text);
  });

  it('parses volumes', () => {
    expect(parseVolumes('data:/data:1Gi')).toEqual([
      { mountPath: '/data', name: 'data', size: '1Gi' }
    ]);
    expect(() => parseVolumes('data:data:1Gi')).toThrow();
    expect(() => parseVolumes('data:/data')).toThrow();
  });

  it('parses generated secrets with optional length', () => {
    expect(parseGenerated('A\nB:64')).toEqual([
      { key: 'A' },
      { key: 'B', length: 64 }
    ]);
    expect(() => parseGenerated('B:x')).toThrow();
  });

  it('parses external secret refs', () => {
    expect(parseExternal('apps/a\napps/b X,Y provider=vault')).toEqual([
      { key: 'apps/a' },
      { key: 'apps/b', properties: ['X', 'Y'], provider: 'vault' }
    ]);
  });

  it('parses port lists', () => {
    expect(parsePortList('443, 587 25')).toEqual([443, 587, 25]);
    expect(parsePortList('')).toEqual([]);
  });
});

describe('spec form', () => {
  it('round-trips a full spec', () => {
    expect(fromForm(toForm(full))).toEqual({ ...full, storage: null });
  });

  it('keeps fields without form field in the advanced JSON', () => {
    const advanced = JSON.parse(toForm(full).advanced);
    expect(advanced).toEqual({
      database: { env: { URL: 'x' } },
      files: full.files,
      oidc: { redirectPath: '/cb' },
      probes: full.probes,
      secrets: { files: full.secrets?.files }
    });
  });

  it('maps provider claims to select values', () => {
    const form = toForm(full);
    expect(form.database).toBe(DEFAULT);
    expect(form.storage).toBe(OFF);
    expect(form.network).toBe('cilium');
    expect(form.ingress).toBe('traefik');
    expect(toForm({ image: 'x' }).ingress).toBe(DEFAULT);
  });

  it('creates a minimal spec from defaults', () => {
    const spec = fromForm({
      ...toForm({ image: ' nginx ' }),
      ports: 'http:80'
    });
    expect(spec).toEqual({
      access: { groups: [], users: [] },
      command: null,
      database: null,
      env: {},
      hosts: [],
      image: 'nginx',
      ingress: null,
      network: null,
      oidc: null,
      ports: [{ name: 'http', port: 80 }],
      replicas: 1,
      secrets: { external: [], generate: [] },
      storage: null,
      volumes: []
    });
  });

  it('turns claims off and on', () => {
    const form = { ...toForm(full), database: OFF, storage: 'garage' };
    const spec = fromForm(form);
    expect(spec.database).toBeNull();
    expect(spec.storage).toEqual({ provider: 'garage' });
  });

  it('names the field of a parse error', () => {
    const bad = (patch: object) => {
      try {
        fromForm({ ...toForm(full), ...patch });
      } catch (error) {
        return (error as FieldError).field;
      }
      throw new Error('no error');
    };
    expect(bad({ env: 'X' })).toBe('env');
    expect(bad({ ports: 'x' })).toBe('ports');
    expect(bad({ advanced: '{' })).toBe('advanced');
    expect(bad({ advanced: '[]' })).toBe('advanced');
    expect(bad({ egressPorts: 'abc' })).toBe('egressPorts');
  });
});

describe('provider options', () => {
  const providers = [
    { kind: 'CertProvider', name: 'le', variant: 'certManager' },
    { kind: 'DnsProvider', name: 'cf', variant: 'externalDns' }
  ] as ProviderInfo[];

  it('lists providers of the kind after off and default', () => {
    expect(providerOptions(providers, 'CertProvider')).toEqual([
      { label: 'Off', value: OFF },
      { label: 'Default provider', value: DEFAULT },
      { label: 'le (certManager)', value: 'le' }
    ]);
    expect(providerOptions(providers, 'IngressProvider', false)).toEqual([
      { label: 'Default provider', value: DEFAULT }
    ]);
  });
});

describe('secret edit', () => {
  it('keeps bare keys and sets assigned ones', () => {
    expect(parseSecretEdit('A\nB=new\n\nC=x=y')).toEqual({
      A: null,
      B: 'new',
      C: 'x=y'
    });
    expect(parseSecretEdit('')).toEqual({});
    expect(() => parseSecretEdit('=x')).toThrow();
  });
});
