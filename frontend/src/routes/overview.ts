import type { AppInfo, RepositoryInfo, TokenInfo } from '#lib/client/index.ts';

/** A list whose feature is off: Kubernetes for apps, the registry for images and tokens. */
export const DISABLED = 'disabled';

/**
 * A list for the overview: the data, `DISABLED` if the API answers with `off_status`,
 * `null` if the call failed.
 */
export const listOf = <T>(
  res: { data?: T; response?: Response },
  offStatus: number
): T | typeof DISABLED | null => {
  if (res.data !== undefined) {
    return res.data;
  }
  // oxlint-disable-next-line unicorn/no-null
  return res.response?.status === offStatus ? DISABLED : null;
};

/** Apps that are not ready come first, then by name. */
export const byHealth = (apps: AppInfo[]): AppInfo[] =>
  apps.toSorted(
    (a, b) => Number(a.ready) - Number(b.ready) || a.name.localeCompare(b.name)
  );

/** Images the cleanup deletes soon: not kept and not running. */
export const removedSoon = (repos: RepositoryInfo[]): number =>
  repos.flatMap((r) => r.images).filter((i) => !i.in_use && !i.kept).length;

const expiry = (t: TokenInfo) =>
  t.expires_at ? new Date(t.expires_at).getTime() : Infinity;

/** Tokens that did not expire, the next to expire first, those without expiry last. */
export const activeTokens = (
  tokens: TokenInfo[],
  now = Date.now()
): TokenInfo[] =>
  tokens
    .filter((t) => expiry(t) > now)
    .toSorted((a, b) => expiry(a) - expiry(b));

const WEEK = 7 * 24 * 3600e3;

/** The token expires within a week. */
export const expiresSoon = (token: TokenInfo, now = Date.now()): boolean =>
  Boolean(token.expires_at) && expiry(token) - now < WEEK;

/** The last part of an image for a short list, e.g. `r.io/team/web:1` is `web:1`. */
export const shortImage = (image: string): string =>
  image.split('/').pop() ?? image;

/** Repositories with the latest push first, those without images last. */
export const byPush = <T extends { pushed?: Date }>(repos: T[]): T[] =>
  repos.toSorted(
    (a, b) => (b.pushed?.getTime() ?? 0) - (a.pushed?.getTime() ?? 0)
  );
