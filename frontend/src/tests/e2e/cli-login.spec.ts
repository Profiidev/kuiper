import { expect } from '@playwright/test';
import { test } from '#test_helpers/e2e-fixture.ts';
import { setupSession } from '#test_helpers/session.ts';
import { expectNoHorizontalOverflow, gotoReady } from '#test_helpers/layout.ts';
import { cliCode } from '../mocks/e2e/data';

const CLI = 'http://localhost:47391/**';

test.describe('cli login', () => {
  test.beforeEach(async ({ context }) => setupSession(context));

  test('hands the code to the waiting cli', async ({ page }) => {
    let received: string | null = null;
    await page.route(CLI, async (route) => {
      received = new URL(route.request().url()).searchParams.get('code');
      await route.fulfill({
        body: 'OK',
        headers: { 'Access-Control-Allow-Origin': '*' }
      });
    });
    // Some browsers let the page close itself, keep it open to check it, the unit test covers the call
    await page.addInitScript(() => {
      window.close = () => undefined;
    });
    await gotoReady(page, '/auth/cli');

    await expect(page.getByText('The CLI is logged in')).toBeVisible();
    expect(received).toBe(cliCode);
    // No sidebar on this page
    await expect(page.getByRole('link', { name: 'Apps' })).toHaveCount(0);
  });

  test('shows the code when no cli is waiting', async ({ page }) => {
    await page.route(CLI, async (route) => route.abort());
    await gotoReady(page, '/auth/cli');

    await expect(page.getByText('Paste this code into it')).toBeVisible();
    await expect(page.getByRole('textbox')).toHaveValue(cliCode);
    await expectNoHorizontalOverflow(page);
  });

  test('needs a session', async ({ page, context }) => {
    await context.clearCookies();
    await page.goto('/auth/cli');
    await expect(page).toHaveURL(/\/login\?redirect=%2Fauth%2Fcli/u);
  });
});
