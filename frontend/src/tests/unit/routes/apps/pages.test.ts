import { describe, expect, it, vi } from 'vitest';
import { load as listLoad } from '#routes/apps/+page.ts';
import { load as detailLoad } from '#routes/apps/[namespace]/[name]/+page.ts';
import { load as providersLoad } from '#routes/providers/+page.ts';
import { status } from '#routes/apps/table.svelte.ts';
import { category } from '#routes/providers/table.svelte.ts';
import { formatData, reformatData } from '#routes/apps/schema.svelte.ts';
import { jsonFetch, runLoad } from '#test_helpers/load.ts';

const createApp = vi.fn();
vi.mock('#lib/client/index.ts', async (original) => ({
  ...(await original<object>()),
  createApp: (...args: unknown[]) => createApp(...args)
}));

const { submitCreate } = await import('#routes/apps/create/submit.ts');

describe('app loads', () => {
  it('lists apps and reads the error', async () => {
    const result = await runLoad(listLoad, {
      fetch: jsonFetch([{ name: 'web' }]),
      url: new URL('http://x/apps?error=not_found')
    });
    expect(result.error).toBe('not_found');
    await expect(result.apps).resolves.toEqual([{ name: 'web' }]);
  });

  it('falls back to empty lists on errors', async () => {
    const result = await runLoad(listLoad, {
      fetch: jsonFetch('nope', 500),
      url: new URL('http://x/apps')
    });
    await expect(result.apps).resolves.toEqual([]);
    const providers = await runLoad(providersLoad, {
      fetch: jsonFetch('x', 403)
    });
    await expect(providers.providers).resolves.toEqual([]);
  });

  it('loads every part of the detail page', async () => {
    const result = await runLoad(detailLoad, {
      fetch: jsonFetch({ keys: ['A'] }),
      params: { name: 'web', namespace: 'apps' }
    });
    expect(result.path).toEqual({ name: 'web', namespace: 'apps' });
    await expect(result.secrets).resolves.toEqual(['A']);
    await expect(result.webhook).resolves.toEqual({ keys: ['A'] });
  });
});

describe('table helpers', () => {
  it('shows ready apps as Ready and others by reason', () => {
    expect(status({ ready: true, reason: 'x' })).toBe('Ready');
    expect(status({ ready: false, reason: 'Failed' })).toBe('Failed');
    expect(status({ ready: false, reason: '' })).toBe('Pending');
  });

  it('names provider categories', () => {
    expect(category('DatabaseProvider')).toBe('Database');
    expect(category('Other')).toBe('Other');
  });
});

describe('settings schema', () => {
  it('wraps selects in lists and back', () => {
    const form = formatData({ image: 'x', storage: { provider: 'garage' } });
    expect(form.storage).toEqual(['garage']);
    expect(form.ingress).toEqual(['default']);
    expect(reformatData({ ...form, ingress: [] }).ingress).toBeNull();
    expect(reformatData({ ...form, storage: [] }).storage).toBeNull();
  });
});

describe('create submit', () => {
  const form = {
    ...formatData({ image: 'nginx' }),
    create_namespace: true,
    name: 'web',
    namespace: 'apps',
    secrets: 'TOKEN=abc'
  };

  it('sends the app and returns its path', async () => {
    createApp.mockResolvedValue({ data: { name: 'web', namespace: 'apps' } });
    await expect(submitCreate(form)).resolves.toEqual({
      path: '/apps/apps/web'
    });
    const body = createApp.mock.calls[0][0].body;
    expect(body).toMatchObject({
      create_namespace: true,
      name: 'web',
      namespace: 'apps',
      secrets: { TOKEN: 'abc' }
    });
    expect(body.spec.image).toBe('nginx');
  });

  it('names the field of a parse error without calling the API', async () => {
    await expect(submitCreate({ ...form, ports: 'bad' })).resolves.toEqual({
      error: 'ports: "bad" is not name:port'
    });
    await expect(
      submitCreate({ ...form, secrets: 'NOVALUE' })
    ).resolves.toMatchObject({
      error: expect.stringContaining('secrets:')
    });
    expect(createApp).not.toHaveBeenCalled();
  });

  it('maps API errors', async () => {
    for (const [status, text] of [
      [409, 'already exists'],
      [403, 'namespaces of your own apps'],
      [400, 'Invalid app'],
      [500, 'Error creating app']
    ] as const) {
      createApp.mockResolvedValue({ error: 'x', response: { status } });
      const result = await submitCreate(form);
      expect('error' in result && result.error).toContain(text);
    }
  });
});
