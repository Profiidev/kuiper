import { afterEach, describe, expect, it, vi } from 'vitest';
import { CLI_CODE_PORT, sendCliCode } from '#lib/backend/cli.ts';

afterEach(() => vi.unstubAllGlobals());

describe('sendCliCode', () => {
  it('sends the escaped code to the cli port', async () => {
    const fetch = vi.fn(async () => Promise.resolve(new Response('OK')));
    vi.stubGlobal('fetch', fetch);
    expect(await sendCliCode('a b&c')).toBe(true);
    expect(fetch).toHaveBeenCalledWith(
      `http://localhost:${CLI_CODE_PORT}/?code=a%20b%26c`
    );
  });

  it('is false when the cli rejects or is not running', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => Promise.resolve(new Response('Error', { status: 400 })))
    );
    expect(await sendCliCode('x')).toBe(false);
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => Promise.reject(new TypeError('Failed to fetch')))
    );
    expect(await sendCliCode('x')).toBe(false);
  });
});
