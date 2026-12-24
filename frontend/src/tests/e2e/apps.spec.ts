import { type Page, expect } from '@playwright/test';
import { test } from '#test_helpers/e2e-fixture.ts';
import { setupSession } from '#test_helpers/session.ts';
import {
  expectNoHorizontalOverflow,
  field,
  gotoReady
} from '#test_helpers/layout.ts';

test('redirects to /login when unauthenticated', async ({ page }) => {
  await gotoReady(page, '/apps');
  await expect(page).toHaveURL(/\/login/);
});

test.describe('apps list', () => {
  test('lists apps with their status', async ({ context, page }) => {
    await setupSession(context);
    await gotoReady(page, '/apps');

    await expect(page.getByRole('heading', { name: 'Apps' })).toBeVisible();
    await expect(page.getByText('web', { exact: true })).toBeVisible();
    await expect(page.getByText('https://web.example.com')).toBeVisible();
    await expect(page.getByText('Pending', { exact: true })).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });

  test('shows an empty state with no apps', async ({ context, page }) => {
    await setupSession(context, 'empty');
    await gotoReady(page, '/apps');

    await expect(page.getByText('No results.')).toBeVisible();
  });

  test('delete asks for the app name', async ({ context, page }) => {
    await setupSession(context);
    await gotoReady(page, '/apps');

    // The delete button of a row is the only button in its last cell.
    await page.getByRole('row', { name: /web/ }).getByRole('button').click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('Type web to confirm').fill('wrong');
    await dialog.getByRole('button', { name: 'Delete' }).click();
    await expect(
      dialog.getByText('Type the name of the app to confirm')
    ).toBeVisible();

    await dialog.getByLabel('Type web to confirm').fill('web');
    await dialog.getByRole('button', { name: 'Retry' }).click();
    await expect(page.getByText('App web deleted')).toBeVisible();
  });
});

test.describe('app create', () => {
  test.beforeEach(async ({ context }) => setupSession(context));

  const next = async (page: Page, times = 1) => {
    for (let i = 0; i < times; i += 1) {
      // oxlint-disable-next-line no-await-in-loop
      await page.getByRole('button', { name: 'Next' }).click();
    }
  };

  const fillApp = async (page: Page, name: string) => {
    await page.getByPlaceholder('my-app').fill(name);
    await page.getByLabel('Image').fill('nginx:1');
    await next(page);
    // The routing step starts with one host
    await page.getByLabel('Host', { exact: true }).fill('web.example.com');
  };

  test('creates an app with rows on every step', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    await page.getByRole('button', { name: 'Add port' }).click();
    await page.getByLabel('Port name').nth(1).fill('api');
    await page.getByLabel('Port', { exact: true }).nth(1).fill('8080');
    await fillApp(page, 'web');

    // A new host starts with one path
    await expect(page.getByLabel('Path', { exact: true })).toHaveValue('/');
    await page.getByLabel('Path', { exact: true }).fill('/api');
    await page
      .getByRole('group', { name: /^Paths/ })
      .getByRole('combobox')
      .click();
    await page.getByRole('option', { name: 'api (8080)' }).click();
    await next(page);

    await page.getByRole('button', { name: 'Add variable' }).click();
    await page.getByLabel('Name', { exact: true }).fill('MODE');
    await page.getByLabel('Value', { exact: true }).fill('one');
    await next(page);

    // Secret values have their own step
    await page.getByRole('button', { name: 'Add secret' }).click();
    await page.getByLabel('Name', { exact: true }).fill('TOKEN');
    await page.getByLabel('Value', { exact: true }).fill('abc');
    await next(page, 4);

    await page.getByRole('button', { name: 'Create' }).click();
    await expect(page).toHaveURL(/\/apps\/web/);
  });

  test('rejects an invalid name and duplicate ports', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    await page.getByPlaceholder('my-app').fill('Not Valid');
    await page.getByRole('button', { name: 'Add port' }).click();
    await page.getByLabel('Port name').nth(1).fill('http');
    await next(page);

    await expect(
      page.getByText('Lowercase letters, digits and dashes only').first()
    ).toBeVisible();
    await expect(page.getByText('Name is used twice')).toBeVisible();

    await page.getByRole('button', { name: 'Remove Ports 2' }).click();
    await expect(page.getByText('Name is used twice')).toHaveCount(0);
  });

  /** The select below a field label. */
  const select = (page: Page, label: string) =>
    page.getByText(label, { exact: true }).locator('..').getByRole('combobox');

  // A centred form that keeps its height does not move
  const formHeight = async (page: Page) =>
    (await page.locator('[data-slot="card"]').first().boundingBox())?.height;

  test('names the first port http and counts the ports', async ({ page }) => {
    await gotoReady(page, '/apps/create');
    const ports = page.getByRole('group', { exact: true, name: 'Ports' });
    const names = page.getByLabel('Port name');

    await expect(ports.locator('[data-slot="badge"]')).toHaveText('1');
    await expect(names.first()).toHaveValue('http');
    // The add button sits at the right edge of the list
    const box = await ports.locator('[data-slot="scroll-area"]').boundingBox();
    const add = await page
      .getByRole('button', { name: 'Add port' })
      .boundingBox();
    expect((add?.x ?? 0) + (add?.width ?? 0)).toBeCloseTo(
      (box?.x ?? 0) + (box?.width ?? 0),
      0
    );
    await page.getByRole('button', { name: 'Add port' }).click();
    await expect(names.nth(1)).toHaveValue('');
    await expect(ports.locator('[data-slot="badge"]')).toHaveText('2');

    await page.getByRole('button', { name: 'Remove Ports 1' }).click();
    await page.getByRole('button', { name: 'Remove Ports 1' }).click();
    await page.getByRole('button', { name: 'Add port' }).click();
    await expect(names.first()).toHaveValue('http');
  });

  test('scrolls ports, hosts and paths instead of moving the form', async ({
    page
  }) => {
    await gotoReady(page, '/apps/create');
    const height = await formHeight(page);
    for (let i = 1; i < 9; i += 1) {
      // oxlint-disable-next-line no-await-in-loop
      await page.getByRole('button', { name: 'Add port' }).click();
      // oxlint-disable-next-line no-await-in-loop
      await page.getByLabel('Port name').nth(i).fill(`p${i}`);
    }
    expect(await formHeight(page)).toBe(height);
    await expect(page.getByLabel('Port name').last()).toBeInViewport();
    await fillApp(page, 'web');

    // Measured once the step change has settled
    await expect(page.getByLabel('Host', { exact: true })).toBeVisible();
    const routingHeight = await formHeight(page);
    for (let i = 1; i < 3; i += 1) {
      // oxlint-disable-next-line no-await-in-loop
      await page.getByRole('button', { name: 'Add host' }).click();
    }
    await expect(
      page.getByText('Hosts').locator('..').getByText('3')
    ).toBeVisible();
    for (let i = 0; i < 4; i += 1) {
      // oxlint-disable-next-line no-await-in-loop
      await page.getByRole('button', { name: 'Add path' }).last().click();
    }
    const paths = page
      .getByRole('group', {
        exact: true,
        name: 'Paths'
      })
      .last();
    await expect(paths.locator('[data-slot="badge"]').first()).toHaveText('5');
    await expect.poll(async () => formHeight(page)).toBe(routingHeight);
  });

  test('turns off cert, DNS and ingress', async ({ page }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    const pick = async (label: string, option: string) => {
      await select(page, label).click();
      await page.getByRole('option', { exact: true, name: option }).click();
      await page.keyboard.press('Escape');
      await expect(page.getByRole('option')).toHaveCount(0);
    };

    // The default DNS provider has a proxy setting, the other one not
    await expect(select(page, 'DNS proxy')).toBeVisible();
    // The defaults name what they are
    await expect(select(page, 'DNS')).toContainText('Default (cloudflare)');
    await expect(select(page, 'DNS proxy')).toContainText(
      'Provider default (proxied)'
    );
    await pick('DNS', 'plain (externalDns)');
    await expect(page.getByText('DNS proxy')).toHaveCount(0);
    await pick('DNS', 'None');
    await pick('Certificate', 'None');

    const request = page.waitForRequest(
      (r) => r.method() === 'POST' && r.url().endsWith('/api/apps')
    );
    await next(page, 6);
    await page.getByRole('button', { name: 'Create' }).click();
    const body = (await request).postDataJSON();
    expect(body.spec.hosts[0]).toMatchObject({ cert: null, dns: null });
    expect(body.spec.ingress).toBeUndefined();
  });

  test('hides the hosts without an ingress provider', async ({ page }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await select(page, 'Ingress provider').click();
    await page.getByRole('option', { exact: true, name: 'None' }).click();
    await expect(page.getByRole('button', { name: 'Add host' })).toBeHidden();

    const request = page.waitForRequest(
      (r) => r.method() === 'POST' && r.url().endsWith('/api/apps')
    );
    await next(page, 6);
    await page.getByRole('button', { name: 'Create' }).click();
    expect((await request).postDataJSON().spec.ingress).toBeNull();
  });

  test('picks a storage class for volumes', async ({ page }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await next(page, 3);

    const volumes = page.getByRole('group', { exact: true, name: 'Volumes' });
    const height = await formHeight(page);
    await page.getByRole('button', { name: 'Add volume' }).click();
    await page.getByRole('button', { name: 'Add volume' }).click();
    await expect(volumes.locator('[data-slot="badge"]')).toHaveText('2');
    expect(await formHeight(page)).toBe(height);

    await expect(select(page, 'Storage class').first()).toHaveText(
      'Cluster default (local-path)'
    );
    await page.getByRole('button', { name: 'Remove volume 2' }).click();
    await page.getByLabel('Name', { exact: true }).fill('data');
    await page.getByLabel('Mount path').fill('/data');
    await select(page, 'Storage class').click();
    await page.getByRole('option', { exact: true, name: 'fast' }).click();

    const request = page.waitForRequest(
      (r) => r.method() === 'POST' && r.url().endsWith('/api/apps')
    );
    await next(page, 3);
    await page.getByRole('button', { name: 'Create' }).click();
    expect((await request).postDataJSON().spec.volumes).toEqual([
      {
        accessMode: 'ReadWriteOnce',
        mountPath: '/data',
        name: 'data',
        size: '1Gi',
        storageClass: 'fast'
      }
    ]);
  });

  test('routes new paths to the first port', async ({ page }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await expect(select(page, 'Port')).toHaveText('http (80)');
    await select(page, 'Port').click();
    await expect(page.getByRole('option')).toHaveText(['http (80)']);
    await page.keyboard.press('Escape');

    await next(page, 6);
    // Both probes check the first port, also while switched off
    await expect(select(page, 'Port').first()).toHaveText('http (80)');
    await expect(select(page, 'Port').last()).toHaveText('http (80)');
  });

  test('hidden integration settings do not block the step', async ({
    page
  }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await next(page, 4);
    await select(page, 'Database').click();
    await page.getByRole('option', { exact: true, name: /^postgres/ }).click();
    await page.keyboard.press('Escape');
    await page.getByRole('button', { name: 'Add variable' }).click();

    await next(page);
    await expect(page.getByText('Required').first()).toBeVisible();

    await select(page, 'Database').click();
    await page.getByRole('option', { exact: true, name: 'None' }).click();
    await page.keyboard.press('Escape');
    await next(page);
    await expect(
      page.getByText('Login and network', { exact: true })
    ).toBeVisible();
  });

  test('config and secrets steps keep their height and fit the screen', async ({
    page
  }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await next(page);
    // The page has 1rem padding around the card
    const screen = page.viewportSize()?.height ?? 0;
    const add = async (button: string, times: number) => {
      for (let i = 0; i < times; i += 1) {
        // oxlint-disable-next-line no-await-in-loop
        await page.getByRole('button', { name: button }).click();
      }
    };

    await expect(page.getByText('Config', { exact: true })).toBeVisible();
    await add('Add variable', 1);
    await add('Add file', 1);
    const config = await formHeight(page);
    await add('Add variable', 6);
    await add('Add file', 3);
    await expect.poll(async () => formHeight(page)).toBe(config);
    expect(config).toBeLessThanOrEqual(screen - 32);

    // Empty rows do not pass the step, remove them again
    for (let i = 7; i > 0; i -= 1) {
      // oxlint-disable-next-line no-await-in-loop
      await page
        .getByRole('button', { name: `Remove Environment variables ${i}` })
        .click();
    }
    for (let i = 4; i > 0; i -= 1) {
      // oxlint-disable-next-line no-await-in-loop
      await page.getByRole('button', { name: `Remove file ${i}` }).click();
    }
    await next(page);

    await expect(page.getByText('Secrets', { exact: true })).toBeVisible();
    await add('Add secret', 1);
    await add('Add generated secret', 1);
    await add('Add external secret', 1);
    const secrets = await formHeight(page);
    await add('Add secret', 4);
    await add('Add generated secret', 4);
    await add('Add external secret', 3);
    await expect.poll(async () => formHeight(page)).toBe(secrets);
    expect(secrets).toBeLessThanOrEqual(screen - 32);
  });

  test('all create steps are equally high', async ({ isMobile, page }) => {
    // Narrow screens stack the fields of a row, so the steps differ there
    test.skip(isMobile, 'desktop layout only');
    await gotoReady(page, '/apps/create');
    await expect(page.getByText('App', { exact: true })).toBeVisible();
    const heights = [await formHeight(page)];
    await fillApp(page, 'web');
    for (const step of [
      'Config',
      'Secrets',
      'Storage',
      'Database and S3',
      'Login and network',
      'Advanced'
    ]) {
      // oxlint-disable-next-line no-await-in-loop
      heights.push(await formHeight(page));
      // oxlint-disable-next-line no-await-in-loop
      await next(page);
      // oxlint-disable-next-line no-await-in-loop
      await expect(page.getByText(step, { exact: true })).toBeVisible();
    }
    heights.push(await formHeight(page));
    for (const height of heights) {
      expect(height).toBe(heights[0]);
    }
  });

  test('volume list fills the free height and scrolls', async ({
    isMobile,
    page
  }) => {
    test.skip(isMobile, 'desktop layout only');
    await gotoReady(page, '/apps/create');
    await expect(page.getByText('App', { exact: true })).toBeVisible();
    const height = await formHeight(page);
    await fillApp(page, 'web');
    await next(page, 3);
    const box = page.getByRole('group', { name: 'Volumes' });
    const add = page.getByRole('button', { name: 'Add volume' });
    await add.click();
    // The scroll box reaches down to the add button
    const area = await box.locator('[data-slot="scroll-area"]').boundingBox();
    const button = await add.boundingBox();
    expect(
      (button?.y ?? 0) - ((area?.y ?? 0) + (area?.height ?? 0))
    ).toBeLessThan(16);
    for (let i = 0; i < 5; i += 1) {
      // oxlint-disable-next-line no-await-in-loop
      await add.click();
    }
    await expect.poll(async () => formHeight(page)).toBe(height);
    await expect(
      page.getByLabel('Name', { exact: true }).last()
    ).toBeInViewport();
  });

  test('picks image pull secrets and keeps the height on probe switches', async ({
    page
  }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await next(page, 6);
    await expect(page.getByText('Advanced', { exact: true })).toBeVisible();

    const height = await formHeight(page);
    const path = page.getByLabel('Path', { exact: true }).first();
    await expect(path).toBeDisabled();
    await page.getByText('Readiness probe').click();
    await expect(path).toBeEnabled();
    expect(await formHeight(page)).toBe(height);
    await page.getByText('Readiness probe').click();

    await select(page, 'Image pull secrets').click();
    await expect(page.getByRole('option')).toHaveText(['ghcr', 'registry']);
    await page.getByRole('option', { name: 'registry' }).click();
    await page.keyboard.press('Escape');
    await expect(page.getByText('Secrets mounted as files')).toHaveCount(0);

    const request = page.waitForRequest(
      (r) => r.method() === 'POST' && r.url().endsWith('/api/apps')
    );
    await page.getByRole('button', { name: 'Create' }).click();
    const body = (await request).postDataJSON();
    expect(body.spec.imagePullSecrets).toEqual(['registry']);
    expect(body.spec.probes).toEqual({});
  });

  test('creates without access fields, the settings edit them', async ({
    page
  }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    for (const step of ['Database and S3', 'Login and network', 'Advanced']) {
      // oxlint-disable-next-line no-await-in-loop
      await next(page, step === 'Database and S3' ? 4 : 1);
      // oxlint-disable-next-line no-await-in-loop
      await expect(page.getByText(step, { exact: true })).toBeVisible();
      // oxlint-disable-next-line no-await-in-loop
      await expect(page.getByText('Users with access')).toHaveCount(0);
    }
    // Database variables show without expanding anything
    await page.getByRole('button', { name: 'Previous' }).click();
    await page.getByRole('button', { name: 'Previous' }).click();
    await select(page, 'Database').click();
    await page.getByRole('option', { exact: true, name: /^postgres/ }).click();
    await page.keyboard.press('Escape');
    await expect(
      page.getByRole('button', { name: 'Add variable' })
    ).toBeVisible();
  });

  test('database and S3 keep the step height and explain the variables', async ({
    isMobile,
    page
  }) => {
    test.skip(isMobile, 'desktop layout only');
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await next(page, 4);
    await expect(
      page.getByText('Database and S3', { exact: true })
    ).toBeVisible();
    const height = await formHeight(page);
    for (const label of ['Database', 'S3 storage']) {
      // oxlint-disable-next-line no-await-in-loop
      await select(page, label).click();
      // oxlint-disable-next-line no-await-in-loop
      await page.getByRole('option').nth(1).click();
      // oxlint-disable-next-line no-await-in-loop
      await page.keyboard.press('Escape');
    }
    await page.getByRole('button', { name: 'Add variable' }).click();
    await expect(page.getByLabel('Bucket')).toBeVisible();
    expect(await formHeight(page)).toBe(height);

    await page
      .getByRole('button', { name: 'About Database variables' })
      .hover();
    await expect(page.getByText(/Without rows/).first()).toBeVisible();
    await page.getByRole('button', { name: 'About S3 variable names' }).hover();
    await expect(page.getByText(/An empty name/).first()).toBeVisible();
  });

  test('forward auth needs no client settings, the own login does', async ({
    page
  }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await next(page, 5);
    await expect(
      page.getByText('Login and network', { exact: true })
    ).toBeVisible();
    await select(page, 'OIDC login').click();
    await page.getByRole('option').nth(1).click();
    await page.keyboard.press('Escape');

    // Forward auth is on from the start, turned off a login is missing
    await page.getByText('Login in front of the app').click();
    await next(page);
    // The error sits below the provider select, not beside a switch
    const error = page.getByText('Turn on at least one kind of login');
    await expect(error).toBeVisible();
    const box = await select(page, 'OIDC login').boundingBox();
    expect((await error.boundingBox())?.y).toBeGreaterThan(
      (box?.y ?? 0) + (box?.height ?? 0) - 1
    );

    await expect(
      page.getByText('Add at least one user or group')
    ).toBeVisible();
    const groups = page.getByPlaceholder('Group name');
    await groups.fill('Web');
    await groups.press('Enter');
    // Not an email, so not added
    const users = page.getByPlaceholder('Email');
    await users.fill('nope');
    await users.press('Enter');
    await users.fill('a@example.com');
    await users.press('Enter');
    await page.getByText('Login in front of the app').click();
    await expect(page.getByLabel('Redirect path')).toHaveCount(0);
    await page.getByText('The app logs in itself').click();
    await expect(page.getByLabel('Client ID variable')).toBeVisible();
    await page.getByLabel('Redirect path').fill('/cb');
    // Switched off again, the own login settings are not sent
    await page.getByText('The app logs in itself').click();

    await next(page);
    const request = page.waitForRequest(
      (r) => r.method() === 'POST' && r.url().endsWith('/api/apps')
    );
    await page.getByRole('button', { name: 'Create' }).click();
    const body = (await request).postDataJSON();
    expect(body.spec.oidc.forwardAuth).toBe(true);
    expect(body.spec.oidc.groups).toEqual(['Web']);
    expect(body.spec.oidc.users).toEqual(['a@example.com']);
    expect(body.spec.oidc.redirectPath).toBeUndefined();
  });

  test('tag inputs are as high as text inputs', async ({ page }) => {
    await gotoReady(page, '/apps/create');
    await fillApp(page, 'web');
    await next(page, 2);
    await page.getByRole('button', { name: 'Add external secret' }).click();
    const input = await page.getByLabel('Path in the store').boundingBox();
    const tags = await page.getByPlaceholder('KEY').locator('..').boundingBox();
    expect(tags?.height).toBe(input?.height);
  });

  test('reports a taken name', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    await fillApp(page, 'taken');
    await next(page, 6);
    await page.getByRole('button', { name: 'Create' }).click();

    await expect(
      page.getByText('The name is taken by an app or reserved by another user.')
    ).toBeVisible();
  });

  test('refuses another image of the built-in registry', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    await page.getByPlaceholder('my-app').fill('web');
    await page.getByLabel('Image').fill('registry.example.com/blog:1');
    await next(page);
    await page.getByLabel('Host', { exact: true }).fill('web.example.com');
    await next(page, 6);
    await page.getByRole('button', { name: 'Create' }).click();

    await expect(
      page.getByText(
        'The app web can only use the registry image registry.example.com/web.'
      )
    ).toBeVisible();
    await expect(page).toHaveURL(/\/apps\/create$/);
  });
});

test.describe('app detail', () => {
  test.beforeEach(async ({ context }) => setupSession(context));

  test('shows status, pods and events', async ({ page }) => {
    await gotoReady(page, '/apps/web');

    // The status shows in the status card only, not next to the name
    await expect(page.getByTestId('app-status')).toHaveCount(0);
    await expect(
      page.getByTestId('app-tab').getByText('sha256:abc')
    ).toBeVisible();
    await expect(page.getByTestId('condition')).toHaveCount(2);
    await expect(page.getByText('web-abc', { exact: true })).toBeVisible();
    await expect(page.getByText('Back-off pulling image')).toBeVisible();
    // Each event and condition names what happened, when and the full message
    const event = page.getByTestId('event');
    await expect(event.getByText('BackOff')).toBeVisible();
    await expect(event.getByText('2x')).toBeVisible();
    await expect(event.getByText(/ago$/)).toBeVisible();
    const waiting = page.getByTestId('condition').nth(1);
    await expect(waiting.getByText('Database is being created')).toBeVisible();
    await expect(waiting.getByText(/ago$/)).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });

  test('redirects to the list for a missing app', async ({ page }) => {
    await gotoReady(page, '/apps/missing');
    await expect(page).toHaveURL(/\/apps(?:\?|$)/);
  });

  test('keeps the tab and settings section in the url', async ({ page }) => {
    await gotoReady(page, '/apps/web');
    const nav = page.getByTestId('app-nav');
    await nav.getByRole('link', { name: 'Settings' }).click();
    await expect(page).toHaveURL(/\/apps\/web\/settings$/);
    await page.getByRole('tab', { name: 'Routing' }).click();
    await expect(page).toHaveURL(/\/apps\/web\/settings\/routing$/);
    await expect(page.getByLabel('Host', { exact: true })).toBeVisible();
    await nav.getByRole('link', { name: 'Overview' }).click();
    await expect(page).toHaveURL(/\/apps\/web$/);
    await page.goBack();
    await expect(page.getByRole('tab', { name: 'Routing' })).toHaveAttribute(
      'data-state',
      'active'
    );

    await gotoReady(page, '/apps/web/logs');
    await expect(page.getByTestId('logs')).toBeVisible();
    const missing = await page.goto('/apps/web/nope');
    expect(missing?.status()).toBe(404);
    // Sections only exist on the settings tab
    const section = await page.goto('/apps/web/logs/routing');
    expect(section?.status()).toBe(404);
  });

  test('shows the nav, tabs and cards without scrollbars or cut borders', async ({
    page
  }) => {
    await gotoReady(page, '/apps/web/settings/routing');
    const list = page.getByRole('tablist');
    await expect(list).toBeVisible();
    // The triggers overflow the list by a pixel, which showed a scrollbar
    const tabs = await list.evaluate((e) => [
      getComputedStyle(e).overflowY,
      getComputedStyle(e).scrollbarWidth
    ]);
    expect(tabs).toEqual(['hidden', 'none']);
    // The scroll box leaves room for the borders of the cards at its edges
    const box = await page.getByTestId('app-tab').boundingBox();
    const card = await page.getByRole('group', { name: 'Hosts' }).boundingBox();
    expect((card?.x ?? 0) + (card?.width ?? 0)).toBeLessThanOrEqual(
      (box?.x ?? 0) + (box?.width ?? 0) - 1
    );
    await expectNoHorizontalOverflow(page);
  });

  test('overview cards fit the page and scroll themselves', async ({
    isMobile,
    page
  }) => {
    test.skip(isMobile, 'narrow screens scroll the whole page');
    await page.setViewportSize({ height: 480, width: 1280 });
    await gotoReady(page, '/apps/web');
    await expect(page.getByTestId('event')).toBeVisible();
    const sizes = await page.evaluate(() => [
      document.documentElement.scrollHeight,
      innerHeight
    ]);
    expect(sizes[0]).toBe(sizes[1]);
    const events = page
      .locator('[data-slot="card"]')
      .filter({ hasText: 'Events' });
    const box = await events.boundingBox();
    expect((box?.y ?? 0) + (box?.height ?? 0)).toBeLessThanOrEqual(480);
    // Deployment and status only take the height they need
    await page.setViewportSize({ height: 720, width: 1280 });
    const deployment = await page
      .locator('[data-slot="card"]')
      .filter({ hasText: 'Deployment' })
      .boundingBox();
    const grown = await events.boundingBox();
    expect(deployment?.height ?? 0).toBeLessThan(grown?.height ?? 0);
  });

  test('shows the page with disabled fields while the app loads', async ({
    page
  }) => {
    await gotoReady(page, '/apps');
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    await page.route('**/api/apps/web', async (route) => {
      await held;
      // On to the mock api
      await route.fallback();
    });
    // The edit link of the row
    await page.getByRole('row', { name: /web/ }).getByRole('link').click();
    const nav = page.getByTestId('app-nav');
    await expect(nav).toBeVisible();
    // The lists of the overview load on their own
    await expect(page.getByText('Loading...').first()).toBeVisible();
    await nav.getByRole('link', { exact: true, name: 'Settings' }).click();

    // No page wide skeleton: the tabs and the disabled form show right away
    await expect(page.getByRole('tab', { name: 'Routing' })).toBeVisible();
    await expect(page.getByLabel('Image')).toBeDisabled();
    await expect(
      page.getByRole('button', { name: 'Save Changes' })
    ).toBeDisabled();
    await expect(page.getByRole('button', { name: 'Redeploy' })).toBeDisabled();

    release();
    await expect(page.getByLabel('Image')).toBeEnabled();
    await expect(page.getByLabel('Image')).toHaveValue(
      'traefik/whoami:v1.10.4'
    );
  });

  test('lists show loading while the app loads', async ({ page }) => {
    await gotoReady(page, '/apps');
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    await page.route('**/api/apps/web', async (route) => {
      await held;
      // On to the mock api
      await route.fallback();
    });
    // The edit link of the row
    await page.getByRole('row', { name: /web/ }).getByRole('link').click();
    await page
      .getByTestId('app-nav')
      .getByRole('link', { exact: true, name: 'Deploys' })
      .click();
    await expect(page.getByRole('cell', { name: 'Loading...' })).toBeVisible();
    release();
    await expect(page.getByRole('cell', { name: 'Loading...' })).toHaveCount(0);
  });

  test('edits the settings', async ({ page }) => {
    await gotoReady(page, '/apps/web/settings');
    await expect(page.getByLabel('Image')).toHaveValue(
      'traefik/whoami:v1.10.4'
    );
    // Each section shows only its own fields
    await expect(page.getByLabel('Host', { exact: true })).toHaveCount(0);
    await page.getByRole('tab', { name: 'Routing' }).click();
    await expect(page.getByLabel('Host', { exact: true })).toHaveValue(
      'web.example.com'
    );
    // Access is only edited here
    await page.getByRole('tab', { name: 'Access' }).click();
    await expect(
      page.getByText('Users with access', { exact: true })
    ).toBeVisible();
    await expect(
      page.getByText('Groups with access', { exact: true })
    ).toBeVisible();
    await page.getByRole('tab', { name: 'Config' }).click();
    const env = page.getByRole('group', { name: 'Environment variables' });
    const names = env.getByLabel('Name', { exact: true });
    await expect(names).toHaveValue('MODE');

    await env.getByRole('button', { name: 'Add variable' }).click();
    await names.nth(1).fill('MODE');
    await page.getByRole('button', { name: 'Save Changes' }).click();
    await expect(page.getByText('Key is used twice')).toBeVisible();

    // Typed right after the failed save, the form must keep it
    await names.nth(1).fill('OTHER');
    await expect(names.nth(1)).toHaveValue('OTHER');
    await page.getByRole('button', { name: /Save Changes|Retry/ }).click();
    await expect(
      page.getByText('Saved, the app is being updated.')
    ).toBeVisible();
  });

  test('refuses another registry image in the settings', async ({ page }) => {
    await gotoReady(page, '/apps/web/settings');

    await page.getByLabel('Image').fill('registry.example.com/blog:1');
    await page.getByRole('button', { name: 'Save Changes' }).click();
    await expect(
      page.getByText(
        'The app web can only use the registry image registry.example.com/web.'
      )
    ).toBeVisible();
  });

  test('warns before leaving a section with unsaved changes', async ({
    page
  }) => {
    await gotoReady(page, '/apps/web/settings');
    // Untouched sections switch without asking
    await page.getByRole('tab', { name: 'Routing' }).click();
    await expect(page).toHaveURL(/\/settings\/routing$/);
    await page.getByRole('tab', { name: 'App' }).click();
    await expect(page).toHaveURL(/\/settings$/);

    const image = page.getByLabel('Image');
    await image.fill('nginx:1');
    await page.getByRole('tab', { name: 'Routing' }).click();
    const dialog = page.getByRole('alertdialog');
    await expect(dialog).toContainText('Discard unsaved changes?');
    await dialog.getByRole('button', { name: 'Stay' }).click();
    await expect(page).toHaveURL(/\/settings$/);
    await expect(page.getByRole('tab', { name: 'App' })).toHaveAttribute(
      'data-state',
      'active'
    );
    await expect(image).toHaveValue('nginx:1');

    // The side nav asks too
    await page
      .getByTestId('app-nav')
      .getByRole('link', { name: 'Logs' })
      .click();
    await dialog.getByRole('button', { name: 'Discard' }).click();
    await expect(page).toHaveURL(/\/apps\/web\/logs$/);
    await page.goBack();
    await expect(page.getByLabel('Image')).toHaveValue(
      'traefik/whoami:v1.10.4'
    );

    // Saved changes leave without asking
    await page.getByLabel('Image').fill('nginx:1');
    await page.getByRole('button', { name: 'Save Changes' }).click();
    await expect(
      page.getByText('Saved, the app is being updated.')
    ).toBeVisible();
    await page.getByRole('tab', { name: 'Routing' }).click();
    await expect(page).toHaveURL(/\/settings\/routing$/);
  });

  test('settings lists grow into the page height', async ({
    isMobile,
    page
  }) => {
    test.skip(isMobile, 'narrow screens scroll the whole page');
    await page.setViewportSize({ height: 900, width: 1280 });
    await gotoReady(page, '/apps/web/settings/config');
    const env = page
      .getByRole('group', { name: 'Environment variables' })
      .locator('[data-slot="scroll-area"]');
    // The create form keeps them at 160px
    expect((await env.boundingBox())?.height ?? 0).toBeGreaterThan(200);
    const save = await page
      .getByRole('button', { name: 'Save Changes' })
      .boundingBox();
    expect((save?.y ?? 0) + (save?.height ?? 0)).toBeLessThanOrEqual(900);
    // Only the height grows, the fields keep a readable width
    expect((await env.boundingBox())?.width ?? 0).toBeLessThanOrEqual(768);
  });

  test('shows errors of other sections', async ({ page }) => {
    await gotoReady(page, '/apps/web/settings');
    // The readiness probe of the advanced section uses the removed port
    await page
      .getByRole('group', { name: 'Ports' })
      .getByRole('button', { name: /Remove/ })
      .click();
    await page.getByRole('button', { name: 'Save Changes' }).click();
    await expect(page.getByTestId('other-error')).toHaveText(
      'Advanced: Port http does not exist'
    );
  });

  test('saves secrets and secret values with one button', async ({ page }) => {
    await gotoReady(page, '/apps/web/settings/secrets');
    await expect(page.getByRole('button', { name: /^Save/ })).toHaveCount(1);
    const panel = page.getByRole('group', { name: 'Secret values' });
    const names = panel.getByLabel('Name', { exact: true });
    const values = panel.getByLabel('Value', { exact: true });

    await expect(names).toHaveValue('TOKEN');
    // The explanation sits behind an info icon, not as text
    await expect(page.getByText(/Values are write only/)).toHaveCount(0);
    await page.getByRole('button', { name: 'About Secret values' }).hover();
    await expect(page.getByText(/Values are write only/).first()).toBeVisible();
    // The rows scroll in a box that grows like the other lists
    await expect(panel.locator('[data-slot="scroll-area"]')).toBeVisible();
    await expect(values).toHaveAttribute(
      'placeholder',
      'Stored, type to replace'
    );
    await page.getByRole('button', { name: 'Add secret' }).click();
    await names.nth(1).fill('OTHER');
    await page.getByRole('button', { name: 'Save Changes' }).click();
    await expect(panel.getByText('Required for a new key')).toBeVisible();

    await values.nth(1).fill('x');
    const spec = page.waitForRequest(
      (r) => r.method() === 'PUT' && r.url().endsWith('/api/apps/web')
    );
    const secrets = page.waitForRequest(
      (r) => r.method() === 'PUT' && r.url().endsWith('/api/apps/web/secrets')
    );
    await page.getByRole('button', { name: /Save Changes|Retry/ }).click();
    await spec;
    // Stored values are kept (null), the new one is sent
    expect((await secrets).postDataJSON()).toEqual({
      values: { OTHER: 'x', TOKEN: null }
    });
    await expect(
      page.getByText('Saved, the app is being updated.')
    ).toBeVisible();
  });

  test('streams logs', async ({ page }) => {
    await gotoReady(page, '/apps/web');
    await page
      .getByTestId('app-nav')
      .getByRole('link', { name: 'Logs' })
      .click();

    await expect(page.getByTestId('logs')).toContainText('listening on :80');
  });

  test('shows the log of the previous run', async ({ page }) => {
    await gotoReady(page, '/apps/web/logs');
    await expect(page.getByTestId('logs')).toContainText('listening on :80');
    await page.getByRole('combobox', { name: 'Run' }).click();
    await page.getByRole('option', { name: 'Previous run' }).click();

    await expect(page.getByTestId('logs')).toContainText(
      'panic: out of memory'
    );
    await expect(page.getByTestId('logs')).not.toContainText('listening on');
  });

  test('logs fill the page height', async ({ isMobile, page }) => {
    test.skip(isMobile, 'narrow screens scroll the whole page');
    await page.setViewportSize({ height: 900, width: 1280 });
    await gotoReady(page, '/apps/web/logs');
    const box = await page.getByTestId('logs').boundingBox();
    // Reaches the bottom of the page, minus its padding
    expect((box?.y ?? 0) + (box?.height ?? 0)).toBeGreaterThan(860);
    expect((box?.y ?? 0) + (box?.height ?? 0)).toBeLessThanOrEqual(900);
  });

  test('lists deploys', async ({ page }) => {
    await gotoReady(page, '/apps/web/deploys');

    await expect(page.getByRole('cell', { name: 'Redeploy' })).toBeVisible();
  });

  test('shows the webhook with a workflow', async ({ page }) => {
    await gotoReady(page, '/apps/web/webhook');

    await expect(field(page, 'URL')).toHaveValue(
      'https://kuiper.example/api/webhook/web'
    );
    await expect(field(page, 'Example')).toHaveValue(/Bearer \$KUIPER_TOKEN/);
    const steps = field(page, 'GitHub Actions steps');
    await expect(steps).toHaveValue(/registry: registry\.example\.com/);
    await expect(steps).toHaveValue(/app: web/);
    // The copy button of the long workflow sits at its top, not in the middle
    const box = await page
      .getByRole('group', { name: 'GitHub Actions steps' })
      .boundingBox();
    const copy = await page
      .getByRole('group', { name: 'GitHub Actions steps' })
      .getByRole('button')
      .boundingBox();
    expect((copy?.y ?? 0) - (box?.y ?? 0)).toBeLessThan(10);
    await expect(
      page.getByRole('link', { exact: true, name: 'access token' })
    ).toHaveAttribute('href', '/registry/tokens');
    await expect(page.getByText('pulls the image tag again')).toHaveCount(0);
    await page.getByRole('button', { name: 'About the webhook' }).hover();
    await expect(
      page.getByText(/pulls the image tag again/).first()
    ).toBeVisible();
    await expect(
      page.getByRole('button', { name: 'Regenerate token' })
    ).toHaveCount(0);
  });

  test('requests a redeploy', async ({ page }) => {
    await gotoReady(page, '/apps/web');
    await page.getByRole('button', { name: 'Redeploy' }).click();
    await expect(page.getByText('Redeploy requested')).toBeVisible();
  });
});

test.describe('providers', () => {
  test('lists providers read-only', async ({ context, page }) => {
    await setupSession(context);
    await gotoReady(page, '/providers');

    await expect(
      page.getByRole('heading', { name: 'Providers' })
    ).toBeVisible();
    await expect(
      page.getByText('traefik', { exact: true }).first()
    ).toBeVisible();
    await expect(page.getByText('MissingCrd')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Create' })).toHaveCount(0);
  });
});
