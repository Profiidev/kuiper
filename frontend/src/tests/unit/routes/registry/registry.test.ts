import { describe, expect, it } from 'vitest';
import {
  byApp,
  endOfDay,
  formatSize,
  pushCommands,
  shortDigest
} from '#routes/registry/format.ts';
import { createTokenSchema } from '#routes/registry/tokens/schema.svelte.ts';

describe('registry format helpers', () => {
  it('formats sizes with binary units', () => {
    expect(formatSize(0)).toBe('0 B');
    expect(formatSize(1023)).toBe('1023 B');
    expect(formatSize(1536)).toBe('1.5 KiB');
    expect(formatSize(5 * 1024 * 1024)).toBe('5.0 MiB');
  });

  it('shortens digests like docker', () => {
    expect(shortDigest(`sha256:${'ab'.repeat(32)}`)).toBe('abababababab');
  });

  it('builds the push commands for the host', () => {
    expect(pushCommands('r.io', 'web')).toEqual([
      'docker login r.io -u token',
      'docker tag my-image r.io/web:latest',
      'docker push r.io/web:latest'
    ]);
  });

  it('moves a date to the end of that day without changing it', () => {
    const picked = new Date(2030, 4, 6);
    const date = endOfDay(picked);
    expect(date.getFullYear()).toBe(2030);
    expect(date.getDate()).toBe(6);
    expect(date.getHours()).toBe(23);
    expect(date.getMinutes()).toBe(59);
    expect(picked.getHours()).toBe(0);
  });
});

describe('byApp', () => {
  it('groups repositories by app in first-seen order', () => {
    const groups = byApp([
      { app: 'web', name: 'web' },
      { app: 'docs', name: 'docs' },
      { app: 'web', name: 'web/api' }
    ]);
    expect(groups).toEqual([
      {
        app: 'web',
        repositories: [
          { app: 'web', name: 'web' },
          { app: 'web', name: 'web/api' }
        ]
      },
      { app: 'docs', repositories: [{ app: 'docs', name: 'docs' }] }
    ]);
  });

  it('returns no groups without repositories', () => {
    expect(byApp([])).toEqual([]);
  });
});

describe('create token schema', () => {
  it('needs a name and allows an empty expiry', () => {
    expect(
      createTokenSchema.safeParse({ expires: undefined, name: 'ci' }).success
    ).toBe(true);
    expect(
      createTokenSchema.safeParse({ expires: undefined, name: '  ' }).success
    ).toBe(false);
  });

  it('refuses an expiry in the past', () => {
    expect(
      createTokenSchema.safeParse({ expires: new Date(2000, 0, 1), name: 'ci' })
        .success
    ).toBe(false);
    expect(
      createTokenSchema.safeParse({ expires: new Date(2999, 0, 1), name: 'ci' })
        .success
    ).toBe(true);
  });

  it('allows today as the last day', () => {
    expect(
      createTokenSchema.safeParse({ expires: new Date(), name: 'ci' }).success
    ).toBe(true);
  });
});
