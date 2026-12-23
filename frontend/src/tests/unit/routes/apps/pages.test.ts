import { describe, expect, it, vi } from 'vitest';
import { load as listLoad } from '#routes/apps/+page.ts';
import { load as detailLoad } from '#routes/apps/[name]/[[tab=tab]]/[[section=section]]/+page.ts';
import { load as createLoad } from '#routes/apps/create/+page.ts';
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
      params: { name: 'web' }
    });
    expect(result.path).toEqual({ name: 'web' });
    await expect(result.secrets).resolves.toEqual(['A']);
    await expect(result.webhook).resolves.toEqual({ keys: ['A'] });
  });

  it('loads the storage classes for the volume selects', async () => {
    const classes = [{ default: true, name: 'local-path' }];
    const create = await runLoad(createLoad, {
      fetch: jsonFetch(classes),
      url: new URL('http://x/apps/create')
    });
    await expect(create.storageClasses).resolves.toEqual(classes);
    const detail = await runLoad(detailLoad, {
      fetch: jsonFetch(classes),
      params: { name: 'web' }
    });
    await expect(detail.storageClasses).resolves.toEqual(classes);
    const failed = await runLoad(createLoad, {
      fetch: jsonFetch('x', 500),
      url: new URL('http://x/apps/create')
    });
    await expect(failed.storageClasses).resolves.toEqual([]);
  });

  it('reads the reserved name to prefill', async () => {
    const create = await runLoad(createLoad, {
      fetch: jsonFetch([]),
      url: new URL('http://x/apps/create?reserved=mine')
    });
    expect(create.reserved).toBe('mine');
    const failed = await runLoad(createLoad, {
      fetch: jsonFetch('x', 404),
      url: new URL('http://x/apps/create')
    });
    expect(failed.reserved).toBeNull();
    await expect(failed.registry).resolves.toEqual(['', []]);
  });

  it('loads the pull secrets for the image pull secret select', async () => {
    const names = ['ghcr'];
    const create = await runLoad(createLoad, {
      fetch: jsonFetch(names),
      url: new URL('http://x/apps/create')
    });
    await expect(create.pullSecrets).resolves.toEqual(names);
    const detail = await runLoad(detailLoad, {
      fetch: jsonFetch(names),
      params: { name: 'web' }
    });
    await expect(detail.pullSecrets).resolves.toEqual(names);
    const failed = await runLoad(createLoad, {
      fetch: jsonFetch('x', 500),
      url: new URL('http://x/apps/create')
    });
    await expect(failed.pullSecrets).resolves.toEqual([]);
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
    expect(reformatData({ ...form, ingress: [] }).ingress).toBeUndefined();
    expect(reformatData({ ...form, storage: [] }).storage).toBeUndefined();
  });
});

describe('create submit', () => {
  const form = {
    ...formatData({ image: 'nginx' }),
    name: 'web',
    secrets: [{ key: 'TOKEN', value: 'abc' }]
  };

  it('sends the app and returns its path', async () => {
    createApp.mockResolvedValue({ data: { name: 'web' } });
    await expect(submitCreate(form)).resolves.toEqual({ path: '/apps/web' });
    const [[{ body }]] = createApp.mock.calls;
    expect(body).toMatchObject({ name: 'web', secrets: { TOKEN: 'abc' } });
    expect(body.spec.image).toBe('nginx');
  });

  it('refuses another image of the registry before sending', async () => {
    createApp.mockClear();
    const result = await submitCreate(
      { ...form, image: 'r.io/blog:1' },
      'r.io'
    );
    expect(result).toEqual({
      error: 'The app web can only use the registry image r.io/web.'
    });
    expect(createApp).not.toHaveBeenCalled();
  });

  it.each([
    [409, 'reserved by another user'],
    [403, 'not allowed to create apps'],
    [400, 'Invalid app, check the image'],
    [500, 'Error creating app']
  ])('maps API status %i', async (code, text) => {
    createApp.mockResolvedValue({ error: 'x', response: { status: code } });
    const result = await submitCreate(form);
    expect('error' in result && result.error).toContain(text);
  });
});
