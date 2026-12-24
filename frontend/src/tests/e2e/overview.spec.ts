import { expect } from '@playwright/test';
import { test } from '#test_helpers/e2e-fixture.ts';
import { setupSession } from '#test_helpers/session.ts';
import {
  expectNoHorizontalOverflow,
  gotoReady,
  openSidebar
} from '#test_helpers/layout.ts';

test.beforeEach(async ({ context }) => {
  await setupSession(context);
});

test('overview page renders inside the app shell', async ({ page }) => {
  await gotoReady(page, '/');

  await expect(page.getByRole('main').getByText(/Overview/)).toBeVisible();
  await expectNoHorizontalOverflow(page);
});

test('overview shows apps, deploys, registry and tokens', async ({ page }) => {
  await gotoReady(page, '/');
  const main = page.getByRole('main');

  await expect(main.getByText('Welcome back, Ada Admin')).toBeVisible();
  await expect(main.getByText('1 / 2')).toBeVisible();
  // The broken app comes first with its reason
  const apps = main
    .locator('li')
    .filter({ has: page.locator('a[href^="/apps/"]') });
  await expect(apps.first()).toContainText('broken');
  await expect(apps.first()).toContainText('Pending');
  await expect(
    main.getByRole('link', { name: 'Open https://web.example.com' })
  ).toHaveAttribute('target', '_blank');
  await expect(main.getByRole('link', { name: 'New' })).toHaveAttribute(
    'href',
    '/apps/create'
  );

  await expect(main.getByText('Redeploy')).toBeVisible();
  await expect(main.getByText(/web:1 @aaaaaaaaaaaa/)).toBeVisible();
  // Registry: 5 MiB + 1 KiB + 2 KiB, one image not kept
  await expect(main.getByText('4 repositories')).toBeVisible();
  await expect(main.getByText('ci', { exact: true })).toBeVisible();
  await expect(main.getByText('laptop', { exact: true })).toBeVisible();
  await expectNoHorizontalOverflow(page);
});

test('overview lists images and pushes via the dialog', async ({ page }) => {
  await gotoReady(page, '/');
  const main = page.getByRole('main');

  // Mine was pushed last, docs has no images
  const repos = main
    .locator('li')
    .filter({ has: page.locator('a[href*="images"]') });
  await expect(repos.first()).toContainText('mine');
  await expect(repos.first()).toContainText('Reserved by Ada Admin');
  await expect(main.getByRole('link', { name: 'web' }).last()).toHaveAttribute(
    'href',
    '/apps/web/images'
  );

  await main.getByRole('button', { exact: true, name: 'Push' }).click();
  const dialog = page.getByRole('dialog');
  const push = dialog
    .getByRole('group', { name: 'Command' })
    .getByRole('textbox')
    .last();
  await expect(push).toHaveValue(
    'docker push registry.example.com/<app>:latest'
  );
  await dialog.getByRole('combobox', { name: 'App' }).click();
  await page.getByRole('option', { name: 'web' }).click();
  await expect(push).toHaveValue('docker push registry.example.com/web:latest');
});

test('overview empty state', async ({ context, page }) => {
  await setupSession(context, 'empty');
  await gotoReady(page, '/');
  const main = page.getByRole('main');

  await expect(main.getByText('No apps yet.')).toBeVisible();
  await expect(main.getByText('No deploys yet.')).toBeVisible();
});

test('sidebar wires up the navigation targets', async ({ page }) => {
  await gotoReady(page, '/');
  await openSidebar(page);

  for (const href of ['/users', '/groups', '/settings']) {
    // oxlint-disable-next-line no-await-in-loop
    await expect(page.locator(`a[href="${href}"]`).first()).toBeAttached();
  }
});

test('navigating to users from the sidebar works', async ({ page }) => {
  await gotoReady(page, '/');
  await openSidebar(page);
  await page.locator('a[href="/users"]').first().click();

  await expect(page).toHaveURL(/\/users/);
  await expect(page.getByRole('heading', { name: 'Users' })).toBeVisible();
});
