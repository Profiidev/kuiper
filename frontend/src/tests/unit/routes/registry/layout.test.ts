import { describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';

const state = vi.hoisted(() => ({
  page: { url: new URL('http://localhost/registry/images') }
}));
vi.mock('$app/state', () => state);

const Layout = (await import('#routes/registry/+layout.svelte')).default;

const at = (path: string, host: string) => {
  state.page.url = new URL(`http://localhost${path}`);
  render(Layout, {
    children: createRawSnippet(() => ({ render: () => '<p>content</p>' })),
    data: { registry: Promise.resolve(host) }
  } as never);
};

describe('registry layout', () => {
  it('explains a missing registry on the images page', async () => {
    at('/registry/images', '');
    expect(await screen.findByText(/not set up/)).toBeTruthy();
    expect(screen.queryByText('content')).toBeNull();
  });

  it('keeps the tokens page without the registry, they log in to the webhook', async () => {
    at('/registry/tokens', '');
    expect(await screen.findByText('content')).toBeTruthy();
  });

  it('shows the page with the registry', async () => {
    at('/registry/images', 'registry.example.com');
    expect(await screen.findByText('content')).toBeTruthy();
  });
});
