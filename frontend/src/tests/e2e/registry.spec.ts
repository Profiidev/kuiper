import { type Page, expect } from '@playwright/test';
import { test } from '#test_helpers/e2e-fixture.ts';
import { setupSession } from '#test_helpers/session.ts';
import {
  expectNoHorizontalOverflow,
  field,
  gotoReady,
  openSidebar
} from '#test_helpers/layout.ts';

const row = (page: Page, name: string) =>
  page.getByRole('row', { name: new RegExp(`^${name} `) });

// The single select of the app of a rule
const appSelect = (page: Page) =>
  page.getByText('App', { exact: true }).locator('..').getByRole('combobox');

test.describe('registry', () => {
  test.beforeEach(async ({ context }) => setupSession(context));

  test('lists one repository per app with its status', async ({ page }) => {
    await gotoReady(page, '/registry/images');

    await expect(page.getByRole('heading', { name: 'Images' })).toBeVisible();
    await expect(
      page.getByText('registry.example.com', { exact: true })
    ).toHaveCount(0);
    const web = row(page, 'web');
    await expect(web).toContainText('In use');
    await expect(web.getByRole('cell', { name: '5.0 MiB' })).toBeVisible();
    await expect(row(page, 'docs')).toContainText('Not deployed');
    await web.getByRole('link', { name: 'Images of web' }).click();
    await expect(page).toHaveURL(/\/apps\/web\/images$/);
  });

  test('shows the push commands in a dialog', async ({ page }) => {
    await gotoReady(page, '/registry/images');

    await page.getByRole('button', { exact: true, name: 'Push' }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog.getByRole('textbox').first()).toHaveValue(
      'docker login registry.example.com -u token'
    );
    await expect(dialog.getByRole('textbox').last()).toHaveValue(
      'docker push registry.example.com/<app>:latest'
    );
    await dialog.getByRole('combobox', { name: 'App' }).click();
    await page.getByRole('option', { name: 'web' }).click();
    await expect(dialog.getByRole('textbox').last()).toHaveValue(
      'docker push registry.example.com/web:latest'
    );
    await expectNoHorizontalOverflow(page);
  });

  test('lists reserved names with their owner', async ({ page }) => {
    await gotoReady(page, '/registry/images');

    await expect(row(page, 'mine')).toContainText('Reserved by Ada Admin');
    await expect(row(page, 'theirs')).toContainText('Reserved by Bob User');
    // Reserved names have no app page yet
    await expect(
      row(page, 'mine').getByRole('link', { name: /^Images of/ })
    ).toHaveCount(0);
    await row(page, 'mine').getByRole('link', { name: 'Create app' }).click();
    await expect(page).toHaveURL(/\/apps\/create\?reserved=mine$/);
    await expect(page.getByLabel('Name', { exact: true })).toHaveValue('mine');
    await expect(page.getByLabel('Image')).toHaveValue(
      'registry.example.com/mine:latest'
    );
  });

  test('the actions of a reserved name are equally high', async ({ page }) => {
    await gotoReady(page, '/registry/images');
    const create = await page
      .getByRole('link', { name: 'Create app' })
      .first()
      .boundingBox();
    const release = await page
      .getByRole('button', { name: /^Release / })
      .first()
      .boundingBox();
    expect(create?.height).toBe(release?.height);
  });

  test('releases a reserved name', async ({ page }) => {
    await gotoReady(page, '/registry/images');

    await page.getByRole('button', { name: 'Release mine' }).click();
    await page
      .getByRole('dialog')
      .getByRole('button', { name: 'Release' })
      .click();
    await expect(page.getByText('Name mine released')).toBeVisible();
  });

  test('suggests own reserved names when creating an app', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    // Only the reservations of the user, not the ones an admin sees of others
    await page.getByRole('button', { name: 'Pushed images' }).click();
    await expect(page.getByRole('menuitem', { name: 'theirs' })).toHaveCount(0);
    await page.getByRole('menuitem', { name: 'mine' }).click();
    await expect(page.getByLabel('Name', { exact: true })).toHaveValue('mine');
    await expect(page.getByLabel('Image')).toHaveValue(
      'registry.example.com/mine:latest'
    );
  });

  test('shows the images table while the registry loads', async ({ page }) => {
    await gotoReady(page, '/apps');
    let release = () => {};
    const held = new Promise<void>((resolve) => {
      release = resolve;
    });
    await page.route('**/api/registry/info', async (route) => {
      await held;
      // On to the mock api
      await route.fallback();
    });
    await openSidebar(page);
    await page.getByRole('link', { exact: true, name: 'Images' }).click();
    // No page wide skeleton, the table shows at once
    await expect(page.getByRole('heading', { name: 'Images' })).toBeVisible();
    release();
    await expect(
      page.getByRole('cell', { exact: true, name: 'web' })
    ).toBeVisible();
  });

  test('redirects /registry to the images', async ({ page }) => {
    await gotoReady(page, '/registry');

    await expect(page).toHaveURL(/\/registry\/images$/);
  });

  test('shows images and access tokens in the sidebar', async ({
    isMobile,
    page
  }) => {
    test.skip(isMobile, 'the sidebar is collapsed on mobile');
    await gotoReady(page, '/registry/images');

    await expect(
      page.getByRole('link', { exact: true, name: 'Images' })
    ).toBeVisible();
    await page.getByRole('link', { name: 'Access Tokens' }).click();
    await expect(page).toHaveURL(/\/registry\/tokens$/);
    await expect(
      page.getByRole('heading', { name: 'Access Tokens' })
    ).toBeVisible();
  });

  test('shows the images of an app on its page', async ({ page }) => {
    await gotoReady(page, '/apps/web/images');

    await expect(
      page.getByRole('group', { name: 'Command' }).getByRole('textbox')
    ).toHaveCount(0);
    await page.getByRole('button', { exact: true, name: 'Push' }).click();
    await expect(
      page
        .getByRole('dialog')
        .getByRole('group', { name: 'Command' })
        .getByRole('textbox')
        .last()
    ).toHaveValue('docker push registry.example.com/web:latest');
    await page
      .getByRole('dialog')
      .getByRole('combobox', { name: 'App' })
      .click();
    await page.getByRole('option', { name: 'broken' }).click();
    await expect(
      page
        .getByRole('dialog')
        .getByRole('group', { name: 'Command' })
        .getByRole('textbox')
        .last()
    ).toHaveValue('docker push registry.example.com/broken:latest');
    await page.keyboard.press('Escape');
    await expect(row(page, '1')).toContainText('In use');
    await expect(
      page.getByRole('cell', { name: 'Removed soon' })
    ).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });

  test('deletes an unused image', async ({ page }) => {
    await gotoReady(page, '/apps/web/images');

    await expect(
      page.getByRole('button', { name: 'Delete aaaaaaaaaaaa' })
    ).toBeDisabled();
    await page.getByRole('button', { name: 'Delete bbbbbbbbbbbb' }).click();
    await page
      .getByRole('dialog')
      .getByRole('button', { name: 'Delete' })
      .click();
    await expect(page.getByText('Image deleted')).toBeVisible();
  });

  test('creates an access token in two steps and shows it once', async ({
    page
  }) => {
    await gotoReady(page, '/registry/tokens');
    await expect(page.getByText('laptop')).toBeVisible();
    await expect(
      page.getByRole('cell', { name: 'All apps' }).first()
    ).toBeVisible();
    await page.getByRole('link', { name: 'Create' }).click();
    await expect(page).toHaveURL(/\/registry\/tokens\/create$/);

    await page.getByLabel('Name').fill('ci');
    await page
      .locator('form')
      .getByRole('button', { exact: true, name: 'Next' })
      .click();
    await page.getByRole('switch', { name: 'Limit to some apps' }).click();
    await page.getByRole('button', { name: 'Add app' }).click();
    const app = appSelect(page);
    await app.click();
    // Only the apps of the user are offered
    await expect(page.getByRole('option')).toHaveText(['web', 'broken']);
    await page.getByRole('option', { exact: true, name: 'web' }).click();
    await page.getByRole('checkbox', { name: 'Push' }).click();
    const request = page.waitForRequest(
      (r) => r.url().endsWith('/api/registry/tokens') && r.method() === 'POST'
    );
    await page.getByRole('button', { name: 'Create' }).click();
    const body = (await request).postDataJSON();
    expect(body.name).toBe('ci');
    expect(body.rules).toEqual([
      { app: 'web', delete: false, pull: true, push: false, redeploy: true }
    ]);

    // The mock answers with the first token
    await expect(page).toHaveURL(
      /\/registry\/tokens\/00000000-0000-0000-0000-0000000000aa$/
    );
    await expect(field(page, 'Token')).toHaveValue('kpr_newtoken');
    await expect(page.getByText('Can not be viewed again!')).toBeVisible();
    await page.reload();
    await expect(field(page, 'Token')).toHaveValue('Can not be viewed.');
  });

  test('picks and clears the token expiry with the calendar', async ({
    page
  }) => {
    await gotoReady(page, '/registry/tokens/create');
    await page.getByLabel('Name').fill('ci');
    const expiry = page.getByRole('button', { exact: true, name: 'Expires' });
    await expect(expiry).toHaveText('Never');
    await expiry.click();

    const calendar = page.locator('[data-slot="popover-content"]');
    // Days before today can not be picked
    await expect(
      calendar.locator('[data-bits-day][data-disabled]').first()
    ).toBeAttached();
    await calendar.getByRole('button', { name: /next/i }).click();
    await calendar
      .locator('[data-bits-day]:not([data-outside-month])', { hasText: /^15$/ })
      .click();
    await expect(expiry).not.toHaveText('Never');

    await page.getByRole('button', { name: 'Never expires' }).click();
    await expect(expiry).toHaveText('Never');

    await expiry.click();
    await calendar.getByRole('button', { name: /next/i }).click();
    await calendar
      .locator('[data-bits-day]:not([data-outside-month])', { hasText: /^15$/ })
      .click();
    await page
      .locator('form')
      .getByRole('button', { exact: true, name: 'Next' })
      .click();
    const request = page.waitForRequest(
      (r) => r.url().endsWith('/api/registry/tokens') && r.method() === 'POST'
    );
    await page.getByRole('button', { name: 'Create' }).click();
    const body = (await request).postDataJSON();
    expect(new Date(body.expires_at).getDate()).toBe(15);
    expect(body.rules).toBeUndefined();
  });

  test('edits a token on its page', async ({ page }) => {
    await gotoReady(page, '/registry/tokens');
    await expect(
      page.getByRole('row', { name: /^ci / }).getByRole('cell', { name: 'web' })
    ).toBeVisible();
    await page.getByRole('link', { name: 'Edit ci' }).click();
    await expect(page).toHaveURL(/\/registry\/tokens\/[-0-9a-f]+$/);
    await expect(
      page.getByRole('heading', { name: 'Token: ci' })
    ).toBeVisible();
    await expect(page.getByLabel('Name')).toHaveValue('ci');
    await expect(appSelect(page)).toHaveText('web');
    await expect(field(page, 'Token')).toHaveValue('Can not be viewed.');

    await page.getByLabel('Name').fill('deploy');
    await page.getByRole('switch', { name: 'Limit to some apps' }).click();
    await expect(
      page.getByText('everything your account may do')
    ).toBeVisible();
    const request = page.waitForRequest(
      (r) => r.url().includes('/api/registry/tokens/') && r.method() === 'PUT'
    );
    await page.getByRole('button', { name: 'Save Changes' }).click();
    const body = (await request).postDataJSON();
    expect(body.name).toBe('deploy');
    expect(body.rules).toBeUndefined();
    expect(new Date(body.expires_at).getFullYear()).toBe(2027);
    await expect(page.getByText('Token deploy updated')).toBeVisible();
  });

  test('regenerates a token and shows the new one', async ({ page }) => {
    await gotoReady(
      page,
      '/registry/tokens/00000000-0000-0000-0000-0000000000aa'
    );
    await page.getByRole('button', { name: 'Regenerate' }).click();
    await page
      .getByRole('dialog')
      .getByRole('button', { name: 'Regenerate' })
      .click();
    await expect(field(page, 'Token')).toHaveValue('kpr_regenerated');
    await expect(page.getByText('the old one no longer works')).toBeVisible();
  });

  test('deletes a token from its page', async ({ page }) => {
    await gotoReady(
      page,
      '/registry/tokens/00000000-0000-0000-0000-0000000000aa'
    );
    await expect(
      page.getByRole('heading', { name: 'Token: laptop' })
    ).toBeVisible();
    await page.getByRole('button', { exact: true, name: 'Delete' }).click();
    await page
      .getByRole('dialog')
      .getByRole('button', { name: 'Delete' })
      .click();
    await expect(page.getByText('Token laptop deleted')).toBeVisible();
    await expect(page).toHaveURL(/\/registry\/tokens$/);
  });

  test('sends a missing token back to the list', async ({ page }) => {
    await gotoReady(
      page,
      '/registry/tokens/00000000-0000-0000-0000-000000000000'
    );
    await expect(page).toHaveURL(/\/registry\/tokens$/);
    await expect(page.getByText('Token not found')).toBeVisible();
  });

  test('deletes an access token', async ({ page }) => {
    await gotoReady(page, '/registry/tokens');

    await page.getByRole('button', { name: 'Delete laptop' }).click();
    await page
      .getByRole('dialog')
      .getByRole('button', { name: 'Delete' })
      .click();
    await expect(page.getByText('Token laptop deleted')).toBeVisible();
  });

  test('deletes the expired tokens', async ({ page }) => {
    await gotoReady(page, '/registry/tokens');

    await page.getByRole('button', { name: 'Delete Expired' }).click();
    const dialog = page.getByRole('dialog');
    await expect(
      dialog.getByText('Permanently delete 1 expired')
    ).toBeVisible();
    await dialog.getByRole('button', { name: 'Delete' }).click();
    await expect(page.getByText('Deleted 1 expired token(s)')).toBeVisible();
  });
});
