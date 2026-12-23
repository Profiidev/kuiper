/** Size in bytes as a short text with binary units, e.g. `12.3 MiB`. */
export const formatSize = (bytes: number): string => {
  const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${value} B` : `${value.toFixed(1)} ${units[unit]}`;
};

/** The digest without its algorithm, shortened like docker does. */
export const shortDigest = (digest: string): string =>
  digest.replace(/^sha256:/, '').slice(0, 12);

/** The commands to log in and push an image of `app`. */
export const pushCommands = (host: string, app: string): string[] => [
  `docker login ${host} -u token`,
  `docker tag my-image ${host}/${app}:latest`,
  `docker push ${host}/${app}:latest`
];

/** The end of the given day in local time. */
export const endOfDay = (date: Date): Date => {
  const end = new Date(date);
  end.setHours(23, 59, 59, 0);
  return end;
};

/** The repositories grouped by their app, in the order the apps first appear. */
export const byApp = <T extends { app: string }>(
  repositories: T[]
): { app: string; repositories: T[] }[] => {
  const groups = new Map<string, T[]>();
  for (const repository of repositories) {
    groups.set(repository.app, [
      ...(groups.get(repository.app) ?? []),
      repository
    ]);
  }
  return [...groups].map(([app, list]) => ({ app, repositories: list }));
};
