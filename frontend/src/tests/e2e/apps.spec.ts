import { expect } from '@playwright/test';
import { test } from '#test_helpers/e2e-fixture.ts';
import { setupSession } from '#test_helpers/session.ts';
import { expectNoHorizontalOverflow, gotoReady } from '#test_helpers/layout.ts';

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

  const fillGeneral = async (
    page: import('@playwright/test').Page,
    name: string
  ) => {
    await page.getByPlaceholder('my-app').first().fill(name);
    await page.getByRole('textbox', { name: 'Namespace' }).fill('apps');
    await page.getByLabel('Image').fill('nginx:1');
    await page.getByRole('button', { name: 'Next' }).click();
    await page.getByRole('button', { name: 'Next' }).click();
  };

  test('creates an app and opens it', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    await fillGeneral(page, 'web');
    await page.getByRole('button', { name: 'Create' }).click();

    await expect(page).toHaveURL(/\/apps\/apps\/web/);
  });

  test('rejects an invalid name', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    await page.getByPlaceholder('my-app').first().fill('Not Valid');
    await page.getByRole('button', { name: 'Next' }).click();

    await expect(
      page.getByText('Lowercase letters, digits and dashes only').first()
    ).toBeVisible();
  });

  test('reports a taken name', async ({ page }) => {
    await gotoReady(page, '/apps/create');

    await fillGeneral(page, 'taken');
    await page.getByRole('button', { name: 'Create' }).click();

    await expect(
      page.getByText('An app or namespace with this name already exists.')
    ).toBeVisible();
  });
});

test.describe('app detail', () => {
  test.beforeEach(async ({ context }) => setupSession(context));

  test('shows status, pods and events', async ({ page }) => {
    await gotoReady(page, '/apps/apps/web');

    await expect(page.getByTestId('app-status')).toHaveText('Ready');
    await expect(
      page.getByRole('tabpanel').getByText('sha256:abc')
    ).toBeVisible();
    await expect(page.getByTestId('condition')).toHaveCount(2);
    await expect(page.getByText('web-abc', { exact: true })).toBeVisible();
    await expect(page.getByText('Back-off pulling image')).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });

  test('redirects to the list for a missing app', async ({ page }) => {
    await gotoReady(page, '/apps/apps/missing');
    await expect(page).toHaveURL(/\/apps(\?|$)/);
  });

  test('edits the settings', async ({ page }) => {
    await gotoReady(page, '/apps/apps/web');
    await page.getByRole('tab', { name: 'Settings' }).click();

    await expect(page.getByLabel('Image')).toHaveValue(
      'traefik/whoami:v1.10.4'
    );
    await expect(page.getByLabel(/^Environment/)).toHaveValue('MODE=one');

    await page.getByLabel(/^Environment/).fill('BROKEN');
    await page.getByRole('button', { name: 'Save Changes' }).click();
    await expect(
      page.getByText('"BROKEN" is not KEY=value').first()
    ).toBeVisible();

    await page.getByLabel(/^Environment/).fill('MODE=two');
    await page.getByRole('button', { name: 'Retry' }).click();
    await expect(
      page.getByText('Saved, the app is being updated.')
    ).toBeVisible();
  });

  test('saves secrets', async ({ page }) => {
    await gotoReady(page, '/apps/apps/web');
    await page.getByRole('tab', { name: 'Secrets' }).click();

    const field = page.getByLabel('Secret values');
    await expect(field).toHaveValue('TOKEN');
    await field.fill('TOKEN\nOTHER=x');
    await page.getByRole('button', { name: 'Save Secrets' }).click();
    await expect(
      page.getByText('Secrets saved, the app restarts with them.')
    ).toBeVisible();
  });

  test('streams logs', async ({ page }) => {
    await gotoReady(page, '/apps/apps/web');
    await page.getByRole('tab', { name: 'Logs' }).click();

    await expect(page.getByTestId('logs')).toContainText('listening on :80');
  });

  test('lists deploys', async ({ page }) => {
    await gotoReady(page, '/apps/apps/web');
    await page.getByRole('tab', { name: 'Deploys' }).click();

    await expect(page.getByRole('cell', { name: 'Redeploy' })).toBeVisible();
  });

  test('shows and regenerates the webhook', async ({ page }) => {
    await gotoReady(page, '/apps/apps/web');
    await page.getByRole('tab', { name: 'Webhook' }).click();

    await expect(page.getByLabel('URL')).toHaveValue(
      'https://kuiper.example/api/webhook/apps/web'
    );
    await expect(page.getByLabel('Example')).toHaveValue(/Bearer hook-token/);
    await page.getByRole('button', { name: 'Regenerate token' }).click();
    await page
      .getByRole('dialog')
      .getByRole('button', { name: 'Regenerate' })
      .click();
    await expect(page.getByText('New token generated')).toBeVisible();
  });

  test('requests a redeploy', async ({ page }) => {
    await gotoReady(page, '/apps/apps/web');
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
