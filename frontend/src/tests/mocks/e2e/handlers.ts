import { HttpResponse, http, ws } from 'msw';
import * as gen from '#lib/client/msw.gen.ts';
import * as data from './data';
import {
  type Client,
  createClient,
  createConfig
} from '#lib/client/client/index.ts';
import type { ClientOptions } from '#lib/client/types.gen.ts';

const client: Client = createClient(createConfig<ClientOptions>());

/**
 * No-op WebSocket mock for the updater channel. The app opens this socket on
 * every page (see `connectWebsocket`); without a handler the preview server
 * answers with `404`, which clutters the test output. Accept the connection and
 * do nothing (never forward to a real server) so no update events fire.
 */
const updaterWs = ws.link('*/api/ws/updater');

/**
 * No-op mock for the public-note update channel. The public-share page opens
 * this socket to learn when the owner revokes access; accept it and stay quiet
 * so the page renders without a dangling connection error.
 */
const publicUpdaterWs = ws.link('*/api/notes/update/*');

/**
 * App-login device channel. The login page opens this socket and renders a QR
 * code from the first message it receives, so emit a fake device code on
 * connection to drive the "App Login" flow.
 */
const appLoginWs = ws.link('*/api/auth/app/device_login');

/** Log stream of an app: sends two lines and stays open. */
const appLogsWs = ws.link('*/api/apps/*/logs');

/**
 * Reuses the generated `handle*` factories (the same mock api the unit
 * tests use). The factories build their URL from the client's `baseUrl`; in the
 * preview server every `/api/*` request is host-rewritten to the backend by
 * `handleFetch`, so we build the handlers with `baseUrl = '*'` to match any
 * origin, then restore the real config for the SDK's actual requests.
 */
const original = client.getConfig();
client.setConfig({ ...original, baseUrl: '*' });

const j = (d: unknown) => HttpResponse.json(d as never) as never;
const scn = (cookies: Record<string, string>) => data.scenarioOf(cookies);

export const handlers = [
  updaterWs.addEventListener('connection', () => {}),
  publicUpdaterWs.addEventListener('connection', () => {}),
  // oxlint-disable-next-line no-shadow
  appLoginWs.addEventListener('connection', ({ client }) => {
    client.send('device-login-code');
  }),

  // oxlint-disable-next-line no-shadow
  appLogsWs.addEventListener('connection', ({ client }) => {
    if (client.url.searchParams.get('previous') === 'true') {
      client.send('panic: out of memory');
      return;
    }
    client.send('starting server');
    client.send('listening on :80');
  }),

  gen.handleIsSetup(({ cookies }) => j(data.isSetupOf(cookies))),
  gen.handleGetOidcSettings(() => j(data.oidcSettings)),
  gen.handleGetUserSettings(() => j({ from_env: [], settings: {} })),
  gen.handleGetGeneralSettings(() =>
    j({ site_url: 'https://kuiper.example/' })
  ),
  gen.handleInfo(({ cookies }) =>
    data.isAnonymous(cookies)
      ? (new HttpResponse(null, { status: 401 }) as never)
      : j(data.adminUser)
  ),
  gen.handleAuthConfig(() => j(data.authConfig)),
  gen.handleMailActive(({ cookies }) => j(data.mailActiveOf(cookies))),
  gen.handleGetMailSettings(() => j(data.mailSettings)),
  gen.handleKey(() => j({ key: 'test-public-key' })),

  // Lists (scenario-aware: `mock_scenario=empty` cookie => empty state).
  gen.handleListGroups(({ cookies }) => j(data.groups[scn(cookies)])),
  gen.handleListUsers(({ cookies }) => j(data.users[scn(cookies)])),

  // Simple lists used by detail/create pages.
  gen.handleListGroupsSimple(({ cookies }) =>
    j(data.simpleGroups[scn(cookies)])
  ),
  gen.handleListUsersSimple(({ cookies }) => j(data.simpleUsers[scn(cookies)])),

  // Details.
  gen.handleGroupInfo(({ params }) =>
    // The uuid is a path param; return a non-admin group for group-staff so its
    // Editable permissions matrix renders (the admin group hides it).
    j(
      params.uuid === 'group-staff' ? data.groupStaffDetails : data.groupDetails
    )
  ),
  gen.handleUserInfo(() => j(data.userDetails)),

  // Apps.
  gen.handleListApps(({ cookies }) => j(data.apps[scn(cookies)])),
  // Before getApp: its `{name}` matches these paths too.
  gen.handleListRecentDeploys(({ cookies }) =>
    j(data.recentDeploys[scn(cookies)])
  ),
  gen.handleListProviders(() => j(data.providers)),
  gen.handleListStorageClasses(() => j(data.storageClasses)),
  gen.handleListPullSecrets(() => j(data.pullSecrets)),
  gen.handleListPrincipals(() => j(data.principals)),
  gen.handleGetApp(({ params }) =>
    params.name === 'missing'
      ? (new HttpResponse(null, { status: 404 }) as never)
      : j(data.appDetails)
  ),
  gen.handleListAppPods(() => j(data.pods)),
  gen.handleListAppEvents(() => j(data.events)),
  gen.handleGetAppSecrets(() => j({ keys: ['TOKEN'] })),
  gen.handleSetAppSecrets(() => j({ keys: ['TOKEN'] })),
  gen.handleGetAppWebhook(() => j(data.webhook)),
  gen.handleRegistryInfo(() => j(data.registryInfo)),
  gen.handleNewCliCode(() => j({ code: data.cliCode })),
  gen.handleListRegistryImages(() => j(data.registryImages)),
  gen.handleDeleteRegistryImage(() => new HttpResponse(null) as never),
  gen.handleReleaseReservation(() => new HttpResponse(null) as never),
  gen.handleListAccessTokens(() => j(data.accessTokens)),
  gen.handleCreateAccessToken(() =>
    j({ info: data.accessTokens[0], token: 'kpr_newtoken' })
  ),
  // Before the delete of one token, whose `:id` would match `expired`
  gen.handleDeleteExpiredAccessTokens(() => j({ deleted: 1 })),
  gen.handleDeleteAccessToken(() => new HttpResponse(null) as never),
  gen.handleGetAccessToken(({ params }) => {
    const token = data.accessTokens.find((t) => t.id === params.id);
    return token
      ? j(token)
      : (new HttpResponse(null, { status: 404 }) as never);
  }),
  gen.handleUpdateAccessToken(async ({ params, request }) =>
    j({
      ...data.accessTokens.find((t) => t.id === params.id),
      ...((await request.json()) as object)
    })
  ),
  gen.handleRegenerateAccessToken(({ params }) =>
    j({
      info: data.accessTokens.find((t) => t.id === params.id),
      token: 'kpr_regenerated'
    })
  ),
  gen.handleCreateApp(async ({ request }) => {
    const body = (await request.json()) as { name: string };
    return body.name === 'taken'
      ? (new HttpResponse(null, { status: 409 }) as never)
      : j({ name: body.name });
  }),
  gen.handleUpdateApp(() => j(data.appDetails)),
  gen.handleRedeployApp(() => new HttpResponse(null, { status: 200 }) as never),
  gen.handleDeleteApp(() => new HttpResponse(null, { status: 200 }) as never),

  // Mutations return a generic success so submit flows resolve.
  gen.handleCreateGroup(() => j({ uuid: 'group-new' })),
  gen.handleCreateUser(() => j({ uuid: 'user-new' })),
  gen.handleSendResetLink(() => new HttpResponse(null, { status: 200 })),

  // Catch-all: any other `/api/*` call resolves with an empty 200 so unmocked
  // Endpoints never crash a page render.
  http.all('*/api/*', () => HttpResponse.json({}))
];

client.setConfig(original);
