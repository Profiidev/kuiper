import { Permission } from '#lib/permissions.svelte.ts';

/** Scenario name read from the `mock_scenario` cookie (set by the e2e tests). */
export type Scenario =
  | 'default'
  | 'empty'
  | 'readonly'
  | 'at-limit'
  | 'transfer-at-limit';

/**
 * List data only varies between `default` and `empty`; the `readonly` scenario
 * reuses the default lists and only changes the note *detail* payload (see
 * `isReadonlyNote`), so a viewer can be exercised without new list fixtures.
 */
export const scenarioOf = (
  cookies: Record<string, string>
): 'default' | 'empty' =>
  cookies.mock_scenario === 'empty' ? 'empty' : 'default';

export const notesScenarioOf = (
  cookies: Record<string, string>
): 'default' | 'empty' | 'at-limit' => {
  if (cookies.mock_scenario === 'empty') {
    return 'empty';
  }
  if (cookies.mock_scenario === 'at-limit') {
    return 'at-limit';
  }
  return 'default';
};

/** True when the note detail should be served as a view-only (can_edit) note. */
export const isReadonlyNote = (cookies: Record<string, string>): boolean =>
  cookies.mock_scenario === 'readonly';

/**
 * The public-share page treats a user whose `info` falls back to the unknown
 * email as an anonymous visitor (and keeps them on the page); any other user is
 * redirected to the authenticated note view. The `mock_anon` cookie makes the
 * `info` endpoint report no session so the anonymous branch renders.
 */
export const isAnonymous = (cookies: Record<string, string>): boolean =>
  cookies.mock_anon === '1';

/** Admin user with every permission, so admin pages render full controls. */
export const adminUser = {
  email: 'admin@example.com',
  name: 'Ada Admin',
  permissions: Object.values(Permission),
  totp_enabled: false,
  uuid: 'user-admin'
};

const simpleUser = { id: 'user-1', name: 'Bob User' };
const simpleGroup = { name: 'Admins', uuid: 'group-admins' };

export const isSetup = {
  db_backend: 'sqlite',
  is_setup: true,
  storage_backend: 'local'
};

/** Returned when the `mock_setup=pending` cookie is set, so /setup renders. */
export const isSetupPending = {
  db_backend: 'sqlite',
  is_setup: false,
  storage_backend: 'local'
};

export const isSetupOf = (cookies: Record<string, string>) =>
  cookies.mock_setup === 'pending' ? isSetupPending : isSetup;

export const authConfig = { mail_enabled: true };
export const mailActive = { active: true };
/** `mock_mail=off` cookie disables mail, unlocking the admin-managed user
 * password/email/avatar controls that hide when mail is configured. */
export const mailActiveOf = (cookies: Record<string, string>) =>
  cookies.mock_mail === 'off' ? { active: false } : mailActive;
export const mailSettings = {
  from_env: [] as string[],
  settings: {
    smtp_enabled: false,
    smtp_from_name: 'Positron',
    smtp_use_tls: false
  }
};
export const siteUrl = { url: 'https://positron.example' };
export const oidcSettings = {
  client_id: '',
  issuer: '',
  scopes: [] as string[]
};

export const groups = {
  default: {
    admin_group: 'group-admins',
    groups: [
      {
        id: 'group-admins',
        name: 'Admins',
        permissions: [Permission.USER_VIEW, Permission.GROUP_VIEW],
        users: [simpleUser]
      },
      { id: 'group-staff', name: 'Staff', permissions: [], users: [] }
    ]
  },
  empty: { admin_group: undefined, groups: [] as unknown[] }
};

export const users = {
  default: [
    {
      email: 'bob@example.com',
      groups: [simpleGroup],
      name: 'Bob User',
      uuid: 'user-1'
    },
    {
      email: 'cara@example.com',
      groups: [],
      name: 'Cara User',
      uuid: 'user-2'
    }
  ],
  empty: [] as unknown[]
};

// Detail payloads.
export const groupDetails = {
  admin_group: 'group-admins',
  group: {
    id: 'group-admins',
    name: 'Admins',
    permissions: [Permission.USER_VIEW],
    users: [simpleUser]
  }
};

// A non-admin group, so the detail page renders the editable permissions
// Matrix (the admin group hides it).
export const groupStaffDetails = {
  admin_group: 'group-admins',
  group: {
    id: 'group-staff',
    name: 'Staff',
    permissions: [] as Permission[],
    users: [] as unknown[]
  }
};

export const userDetails = {
  email: 'bob@example.com',
  groups: [simpleGroup],
  name: 'Bob User',
  oidc_user: false,
  permissions: [Permission.USER_VIEW],
  uuid: 'user-1'
};

export const simpleUsers = { default: [simpleUser], empty: [] as unknown[] };
// The note owner (simpleUser) plus another user, so the note's share control
// Has someone to share with (the owner is filtered out of the options).
export const noteUsers = {
  default: [simpleUser, { id: 'user-2', name: 'Cara User' }],
  empty: [] as unknown[]
};
export const simpleGroups = { default: [simpleGroup], empty: [] as unknown[] };

const appSpec = {
  access: { groups: [], users: [] },
  env: { MODE: 'one' },
  hosts: [{ host: 'web.example.com' }],
  image: 'traefik/whoami:v1.10.4',
  ports: [{ name: 'http', port: 80 }],
  probes: { readiness: { path: '/health', port: 'http' } },
  replicas: 1,
  secrets: { generate: [{ key: 'SECRET' }] }
};

export const apps = {
  default: [
    {
      image: appSpec.image,
      name: 'web',
      ready: true,
      reason: 'Ready',
      uid: 'app-web',
      urls: ['https://web.example.com']
    },
    {
      image: 'nginx:1',
      name: 'broken',
      ready: false,
      reason: 'Pending',
      uid: 'app-broken',
      urls: []
    }
  ],
  empty: [] as unknown[]
};

export const appDetails = {
  name: 'web',
  spec: appSpec,
  status: {
    conditions: [
      {
        lastTransitionTime: '2026-01-01T00:00:00Z',
        message: 'All integrations are ready',
        reason: 'Ready',
        status: 'True',
        type: 'Ready'
      },
      {
        lastTransitionTime: '2026-01-01T00:00:00Z',
        message: 'Database is being created',
        reason: 'Waiting',
        status: 'False',
        type: 'Database'
      }
    ],
    digest: 'sha256:abc',
    history: [
      {
        at: '2026-01-02T00:00:00Z',
        digest: 'sha256:abc',
        image: appSpec.image,
        reason: 'Redeploy'
      }
    ],
    urls: ['https://web.example.com']
  },
  uid: 'app-web'
};

export const recentDeploys = {
  default: [
    {
      app: 'web',
      at: '2026-01-02T00:00:00Z',
      digest: `sha256:${'a'.repeat(64)}`,
      image: 'registry.example.com/web:1',
      reason: 'Redeploy'
    },
    {
      app: 'broken',
      at: '2026-01-01T00:00:00Z',
      image: 'nginx:1',
      reason: 'Created'
    }
  ],
  empty: [] as unknown[]
};

export const providers = [
  {
    default: true,
    kind: 'IngressProvider',
    message: '',
    name: 'traefik',
    proxy: false,
    ready: true,
    reason: 'Available',
    variant: 'traefik'
  },
  {
    default: true,
    kind: 'DatabaseProvider',
    message: 'CRD databases.kinda.rocks is missing',
    name: 'postgres',
    proxy: false,
    ready: false,
    reason: 'MissingCrd',
    variant: 'dbOperator'
  },
  {
    default: true,
    kind: 'DnsProvider',
    message: '',
    name: 'cloudflare',
    proxied: true,
    proxy: true,
    ready: true,
    reason: 'Available',
    variant: 'externalDns'
  },
  {
    default: false,
    kind: 'DnsProvider',
    message: '',
    name: 'plain',
    proxy: false,
    ready: true,
    reason: 'Available',
    variant: 'externalDns'
  }
];

export const storageClasses = [
  { default: false, name: 'fast' },
  { default: true, name: 'local-path' }
];

export const pullSecrets = ['ghcr', 'registry'];

export const principals = {
  groups: [{ name: 'Admins', uuid: 'group-admins' }],
  users: [{ name: 'Admin', uuid: 'user-admin' }]
};

export const pods = [
  { name: 'web-abc', phase: 'Running', ready: true, restarts: 0 }
];

export const events = [
  {
    count: 2,
    last: '2026-01-01T00:00:00Z',
    message: 'Back-off pulling image',
    object: 'Pod/web-abc',
    reason: 'BackOff',
    type: 'Warning'
  }
];

export const webhook = {
  registry: 'registry.example.com',
  url: 'https://kuiper.example/api/webhook/web'
};

export const registryInfo = { host: 'registry.example.com' };

export const registryImages = [
  {
    images: [
      {
        digest: `sha256:${'a'.repeat(64)}`,
        first_seen: '2026-01-02T00:00:00Z',
        in_use: true,
        kept: true,
        size: 5 * 1024 * 1024,
        tags: ['1']
      },
      {
        digest: `sha256:${'b'.repeat(64)}`,
        first_seen: '2026-01-01T00:00:00Z',
        in_use: false,
        kept: false,
        size: 1024,
        tags: []
      }
    ],
    name: 'web',
    reservation: null
  },
  {
    images: [],
    name: 'docs',
    reservation: null
  },
  {
    images: [
      {
        digest: `sha256:${'c'.repeat(64)}`,
        first_seen: '2026-01-03T00:00:00Z',
        in_use: false,
        kept: true,
        size: 2048,
        tags: ['latest']
      }
    ],
    name: 'mine',
    reservation: { owner: 'user-admin', owner_name: 'Ada Admin' }
  },
  {
    images: [],
    name: 'theirs',
    reservation: { owner: 'user-1', owner_name: 'Bob User' }
  }
];

export const accessTokens = [
  {
    created_at: '2026-01-01T00:00:00Z',
    expires_at: undefined,
    id: '00000000-0000-0000-0000-0000000000aa',
    last_used_at: undefined,
    name: 'laptop',
    rules: null
  },
  {
    created_at: '2026-01-02T00:00:00Z',
    expires_at: '2027-01-01T00:00:00Z',
    id: '00000000-0000-0000-0000-0000000000ab',
    last_used_at: '2026-01-03T00:00:00Z',
    name: 'ci',
    rules: [
      { app: 'web', delete: false, pull: true, push: true, redeploy: true }
    ]
  },
  {
    created_at: '2025-01-01T00:00:00Z',
    expires_at: '2025-06-01T00:00:00Z',
    id: '00000000-0000-0000-0000-0000000000ac',
    last_used_at: undefined,
    name: 'old',
    rules: null
  }
];

/** The login code the CLI login page hands to the CLI. */
export const cliCode = '6f1c2a5e-0000-4000-8000-000000000000';
