import { describe, expect, it } from 'vitest';
import { curl, siteUrl, workflow } from '#routes/apps/[name]/webhook.ts';

const webhook = {
  registry: 'registry.example.com',
  url: 'https://kuiper.example/api/webhook/web'
};

describe('webhook snippets', () => {
  it('strips the webhook path from the url', () => {
    expect(siteUrl(webhook, 'web')).toBe('https://kuiper.example');
    expect(
      siteUrl({ url: 'https://example.com/kuiper/api/webhook/web' }, 'web')
    ).toBe('https://example.com/kuiper');
  });

  it('builds and pushes with the registry', () => {
    const steps = workflow(webhook, 'web');
    expect(steps).toContain('uses: profiidev/kuiper@v0');
    expect(steps).toContain('registry: registry.example.com');
    expect(steps).toContain('app: web');
    expect(steps).toContain(`tags: \${{ steps.kuiper.outputs.image }}`);
  });

  it('only redeploys without the registry', () => {
    const steps = workflow({ url: webhook.url }, 'web');
    expect(steps).not.toContain('registry:');
    expect(steps).not.toContain('build-push-action');
    expect(steps).toContain('url: https://kuiper.example');
  });

  it('keeps the token out of the curl example', () => {
    expect(curl(webhook)).toBe(
      'curl -X POST -H "Authorization: Bearer $KUIPER_TOKEN" https://kuiper.example/api/webhook/web'
    );
  });
});
