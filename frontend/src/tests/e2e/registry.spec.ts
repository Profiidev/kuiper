import { type Page, expect } from '@playwright/test';
import { test } from '#test_helpers/e2e-fixture.ts';
import { setupSession } from '#test_helpers/session.ts';
import { expectNoHorizontalOverflow, gotoReady } from '#test_helpers/layout.ts';

const row = (page: Page, name: string) =>
  page.getByRole('row', { name: new RegExp(`^${name} `) });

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

    await expect(page.getByRole('textbox', { name: 'Command' })).toHaveCount(0);
    await page.getByRole('button', { exact: true, name: 'Push' }).click();
    await expect(
      page.getByRole('dialog').getByRole('textbox', { name: 'Command' }).last()
    ).toHaveValue('docker push registry.example.com/web:latest');
    await page
      .getByRole('dialog')
      .getByRole('combobox', { name: 'App' })
      .click();
    await page.getByRole('option', { name: 'broken' }).click();
    await expect(
      page.getByRole('dialog').getByRole('textbox', { name: 'Command' }).last()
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

  test('creates an access token and shows it once', async ({ page }) => {
    await gotoReady(page, '/registry/tokens');

    await expect(page.getByText('laptop')).toBeVisible();
    await expect(page.getByText('registry.example.com')).toHaveCount(0);
    // Dates of a token are shown, not only the empty ones
    await expect(
      page.getByRole('row', { name: /^ci / }).getByRole('cell').nth(3)
    ).not.toHaveText('Never');
    await page
      .getByRole('button', { exact: true, name: 'Create' })
      .first()
      .click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('Name').fill('ci');
    await dialog.getByRole('button', { name: 'Create' }).click();
    await expect(
      page.getByRole('textbox', { exact: true, name: 'Access token' })
    ).toHaveValue('kpr_newtoken');
  });

  test('picks and clears the token expiry with the calendar', async ({
    page
  }) => {
    await gotoReady(page, '/registry/tokens');
    await page
      .getByRole('button', { exact: true, name: 'Create' })
      .first()
      .click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('Name').fill('ci');
    const expiry = dialog.getByRole('button', { exact: true, name: 'Expires' });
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

    await dialog.getByRole('button', { name: 'Never expires' }).click();
    await expect(expiry).toHaveText('Never');

    await expiry.click();
    await calendar.getByRole('button', { name: /next/i }).click();
    await calendar
      .locator('[data-bits-day]:not([data-outside-month])', { hasText: /^15$/ })
      .click();
    const request = page.waitForRequest(
      (r) => r.url().endsWith('/api/registry/tokens') && r.method() === 'POST'
    );
    await dialog.getByRole('button', { name: 'Create' }).click();
    const body = (await request).postDataJSON();
    expect(new Date(body.expires_at).getDate()).toBe(15);
    await expect(
      page.getByRole('textbox', { exact: true, name: 'Access token' })
    ).toHaveValue('kpr_newtoken');
  });

  test('creates a token limited to apps', async ({ page }) => {
    await gotoReady(page, '/registry/tokens');

    await expect(page.getByRole('cell', { name: 'All apps' })).toBeVisible();
    await page
      .getByRole('button', { exact: true, name: 'Create' })
      .first()
      .click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('Name').fill('ci');
    await dialog.getByRole('switch', { name: 'Limit to some apps' }).click();
    await dialog.getByRole('button', { name: 'Add app' }).click();
    await dialog.getByLabel('App', { exact: true }).fill('web');
    await dialog.getByRole('checkbox', { name: 'Push' }).click();
    const request = page.waitForRequest(
      (r) => r.url().endsWith('/api/registry/tokens') && r.method() === 'POST'
    );
    await dialog.getByRole('button', { name: 'Create' }).click();
    expect((await request).postDataJSON().rules).toEqual([
      { app: 'web', delete: false, pull: true, push: false, redeploy: true }
    ]);
  });

  test('edits the apps of a token', async ({ page }) => {
    await gotoReady(page, '/registry/tokens');

    await expect(
      page.getByRole('row', { name: /^ci / }).getByRole('cell', { name: 'web' })
    ).toBeVisible();
    await page.getByRole('button', { name: 'Edit ci' }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog.getByLabel('App', { exact: true })).toHaveValue('web');
    await dialog.getByRole('switch', { name: 'Limit to some apps' }).click();
    const request = page.waitForRequest(
      (r) => r.url().includes('/api/registry/tokens/') && r.method() === 'PUT'
    );
    await dialog.getByRole('button', { name: 'Save' }).click();
    expect((await request).postDataJSON()).toEqual({});
    await expect(page.getByText('Token ci updated')).toBeVisible();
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
});
