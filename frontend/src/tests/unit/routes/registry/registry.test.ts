import { describe, expect, it } from 'vitest';
import {
  endOfDay,
  foreignImageError,
  formatSize,
  imageRepository,
  imageStatus,
  pushCommands,
  registryImage,
  repositoryStatus,
  reservedNames,
  shortDigest,
  totalSize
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

describe('status', () => {
  it('names the cleanup state of an image', () => {
    expect(imageStatus({ in_use: true, kept: false })).toBe('In use');
    expect(imageStatus({ in_use: false, kept: true })).toBe('Kept');
    expect(imageStatus({ in_use: false, kept: false })).toBe('Removed soon');
  });

  it('names the state of a repository', () => {
    const used = { images: [{ in_use: true }] };
    expect(repositoryStatus(used)).toBe('In use');
    expect(repositoryStatus({ images: [] })).toBe('Not deployed');
    expect(
      repositoryStatus({ ...used, reservation: { owner_name: 'Bob' } })
    ).toBe('Reserved by Bob');
  });

  it('adds up the image sizes', () => {
    expect(totalSize([{ size: 1 }, { size: 2 }])).toBe(3);
    expect(totalSize([])).toBe(0);
  });
});

describe('image ownership', () => {
  it('reads the repository like the backend', () => {
    expect(imageRepository('r.io/web:1', 'r.io')).toBe('web');
    expect(imageRepository('r.io/web@sha256:abc', 'r.io')).toBe('web');
    expect(imageRepository('r.io:5000/web', 'r.io:5000')).toBe('web');
    expect(imageRepository('r.io/web/api:1', 'r.io')).toBe('web/api');
    expect(imageRepository('nginx:1', 'r.io')).toBeUndefined();
    expect(imageRepository('r.io.evil/web', 'r.io')).toBeUndefined();
    expect(imageRepository('r.io/web', '')).toBeUndefined();
  });

  it('allows only the image of the app itself', () => {
    expect(foreignImageError('r.io/web:1', 'r.io', 'web')).toBeUndefined();
    expect(foreignImageError(' nginx:1 ', 'r.io', 'web')).toBeUndefined();
    expect(foreignImageError('r.io/blog:1', 'r.io', 'web')).toBe(
      'The app web can only use the registry image r.io/web.'
    );
  });
});

describe('reservations', () => {
  it('builds the image of a pushed name', () => {
    expect(registryImage('r.io', 'web')).toBe('r.io/web:latest');
  });

  it('lists only the names reserved for the user', () => {
    const repos = [
      { name: 'web', reservation: null },
      { name: 'mine', reservation: { owner: 'me' } },
      { name: 'theirs', reservation: { owner: 'other' } },
      { name: 'old' }
    ];
    expect(reservedNames(repos, 'me')).toEqual(['mine']);
    expect(reservedNames([], 'me')).toEqual([]);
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
