import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import Page from '#routes/+page.svelte';
import { load } from '#routes/+page.ts';
import {
  DISABLED,
  activeTokens,
  byHealth,
  byPush,
  expiresSoon,
  listOf,
  removedSoon,
  shortImage
} from '#routes/overview.ts';
import type { AppInfo, RepositoryInfo, TokenInfo } from '#lib/client/index.ts';
import { jsonFetch, runLoad } from '#test_helpers/load.ts';

const app = (name: string, ready: boolean): AppInfo => ({
  image: 'web:1',
  name,
  ready,
  reason: ready ? 'Ready' : 'ImagePullBackOff',
  uid: name,
  urls: ready ? [`https://${name}.example.com`] : []
});

const token = (name: string, expires?: string): TokenInfo => ({
  created_at: new Date('2026-01-01T00:00:00Z'),
  expires_at: expires ? new Date(expires) : undefined,
  id: name,
  name
});

const NOW = new Date('2026-06-01T00:00:00Z').getTime();

describe('overview helpers', () => {
  it('lists apps that are not ready first', () => {
    const sorted = byHealth([
      app('b', true),
      app('z', false),
      app('a', true),
      app('c', false)
    ]);
    expect(sorted.map((a) => a.name)).toEqual(['c', 'z', 'a', 'b']);
  });

  it('counts the images the cleanup removes soon', () => {
    const image = (in_use: boolean, kept: boolean) => ({
      digest: 'sha256:x',
      in_use,
      kept,
      size: 1,
      tags: []
    });
    const repos: RepositoryInfo[] = [
      { images: [image(true, true), image(false, false)], name: 'web' },
      { images: [image(false, true), image(false, false)], name: 'docs' }
    ];
    expect(removedSoon(repos)).toBe(2);
    expect(removedSoon([])).toBe(0);
  });

  it('sorts active tokens by expiry, without expiry last', () => {
    const tokens = [
      token('never'),
      token('expired', '2026-05-01T00:00:00Z'),
      token('later', '2026-12-01T00:00:00Z'),
      token('soon', '2026-06-03T00:00:00Z')
    ];
    expect(activeTokens(tokens, NOW).map((t) => t.name)).toEqual([
      'soon',
      'later',
      'never'
    ]);
  });

  it('flags tokens that expire within a week', () => {
    expect(expiresSoon(token('soon', '2026-06-03T00:00:00Z'), NOW)).toBe(true);
    expect(expiresSoon(token('later', '2026-12-01T00:00:00Z'), NOW)).toBe(
      false
    );
    expect(expiresSoon(token('never'), NOW)).toBe(false);
  });

  it('lists the latest pushed repository first', () => {
    const repos = [
      { name: 'none' },
      { name: 'old', pushed: new Date('2026-01-01T00:00:00Z') },
      { name: 'new', pushed: new Date('2026-02-01T00:00:00Z') }
    ];
    expect(byPush(repos).map((r) => r.name)).toEqual(['new', 'old', 'none']);
  });

  it('shortens images to their last part', () => {
    expect(shortImage('r.io/team/web:1')).toBe('web:1');
    expect(shortImage('nginx')).toBe('nginx');
  });

  it('tells disabled features from failed calls', () => {
    expect(listOf({ data: [1] }, 503)).toEqual([1]);
    expect(listOf({ response: new Response(null, { status: 503 }) }, 503)).toBe(
      DISABLED
    );
    expect(
      listOf({ response: new Response(null, { status: 500 }) }, 503)
    ).toBeNull();
  });
});

describe('overview load', () => {
  it('loads every list', async () => {
    const result = await runLoad(load, { fetch: jsonFetch([]) });
    await expect(result.apps).resolves.toEqual([]);
    await expect(result.deploys).resolves.toEqual([]);
    await expect(result.images).resolves.toEqual([]);
    await expect(result.tokens).resolves.toEqual([]);
  });

  it('marks Kubernetes as disabled on 503', async () => {
    const result = await runLoad(load, { fetch: jsonFetch('off', 503) });
    await expect(result.apps).resolves.toBe(DISABLED);
    await expect(result.deploys).resolves.toBe(DISABLED);
    await expect(result.images).resolves.toBeNull();
    await expect(result.registry).resolves.toBe('');
  });

  it('marks the registry as disabled on 404', async () => {
    const result = await runLoad(load, { fetch: jsonFetch('off', 404) });
    await expect(result.images).resolves.toBe(DISABLED);
    await expect(result.apps).resolves.toBeNull();
  });
});

describe('overview page', () => {
  it('renders the overview with its cards', async () => {
    const user = {
      email: 'a@b.c',
      name: 'Ada',
      oidc_user: false,
      permissions: [],
      uuid: 'u'
    };
    render(Page, {
      props: {
        data: {
          apps: Promise.resolve([app('web', true), app('broken', false)]),
          deploys: Promise.resolve([]),
          images: Promise.resolve(DISABLED),
          registry: Promise.resolve(''),
          tokens: Promise.resolve([]),
          user: Promise.resolve(user)
        } as never
      }
    });
    expect(await screen.findByText('Welcome back, Ada')).toBeInTheDocument();
    expect(await screen.findByText('1 / 2')).toBeInTheDocument();
    expect(screen.getByText('ImagePullBackOff')).toBeInTheDocument();
    expect(screen.getByText('No deploys yet.')).toBeInTheDocument();
    expect(screen.getAllByText('Registry is disabled.')).toHaveLength(2);
    // No create permission
    expect(screen.queryByRole('link', { name: 'New' })).toBeNull();
  });
});
