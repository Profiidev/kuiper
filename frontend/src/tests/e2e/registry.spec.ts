import { expect } from '@playwright/test';
import { test } from '#test_helpers/e2e-fixture.ts';
import { setupSession } from '#test_helpers/session.ts';
import { expectNoHorizontalOverflow, gotoReady } from '#test_helpers/layout.ts';

test.describe('registry', () => {
  test.beforeEach(async ({ context }) => setupSession(context));

  test('lists images with their status and push commands', async ({ page }) => {
    await gotoReady(page, '/registry/images');

    await expect(page.getByRole('heading', { name: 'Images' })).toBeVisible();
    await expect(page.getByRole('textbox').first()).toHaveValue(
      'docker login registry.example.com -u token'
    );
    await expect(page.getByText('In use')).toBeVisible();
    await expect(page.getByText('Removed soon')).toBeVisible();
    await expect(page.getByText('5.0 MiB')).toBeVisible();
    await expectNoHorizontalOverflow(page);
  });

  test('groups the repositories by app', async ({ page }) => {
    await gotoReady(page, '/registry/images');

    const web = page.locator('[data-slot="card"]', {
      has: page.getByRole('link', { exact: true, name: 'web' })
    });
    await expect(
      web.getByRole('heading', { name: 'registry.example.com/web/api' })
    ).toBeVisible();
    await expect(
      web.getByRole('heading', {
        exact: true,
        name: 'registry.example.com/web'
      })
    ).toBeVisible();
    await expect(
      page.getByRole('link', { exact: true, name: 'docs' })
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

    await expect(page.getByRole('link', { name: 'Images' })).toBeVisible();
    await page.getByRole('link', { name: 'Access Tokens' }).click();
    await expect(page).toHaveURL(/\/registry\/tokens$/);
    await expect(
      page.getByRole('heading', { name: 'Access Tokens' })
    ).toBeVisible();
  });

  test('deletes an unused image', async ({ page }) => {
    await gotoReady(page, '/registry/images');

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
    // Dates of a token are shown, not only the empty ones
    await expect(
      page.getByRole('row', { name: /^ci / }).getByRole('cell').nth(3)
    ).not.toHaveText('Never');
    await page.getByRole('button', { name: 'Create' }).click();
    const dialog = page.getByRole('dialog');
    await dialog.getByLabel('Name').fill('ci');
    await dialog.getByRole('button', { name: 'Create' }).click();
    await expect(
      page.getByRole('textbox', { exact: true, name: 'Access token' })
    ).toHaveValue('kpr_newtoken');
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
