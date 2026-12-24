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

/** Stands for any app name in the push commands. */
export const PLACEHOLDER = '<app>';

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

/** The image of a pushed name, as an app uses it. */
export const registryImage = (host: string, name: string): string =>
  `${host}/${name}:latest`;

/** The names reserved for `user`, admins also see the reservations of others. */
export const reservedNames = (
  repositories: { name: string; reservation?: { owner: string } | null }[],
  user: string
): string[] =>
  repositories.filter((r) => r.reservation?.owner === user).map((r) => r.name);

/** Total size of the images in bytes. */
export const totalSize = (images: { size: number }[]): number =>
  images.reduce((sum, i) => sum + i.size, 0);

/** The state of an image for the cleanup. */
export const imageStatus = (image: {
  in_use: boolean;
  kept: boolean;
}): string => {
  if (image.in_use) {
    return 'In use';
  }
  return image.kept ? 'Kept' : 'Removed soon';
};

/** The state of a repository: reserved, running or only pushed. */
export const repositoryStatus = (repo: {
  reservation?: { owner_name: string } | null;
  images: { in_use: boolean }[];
}): string => {
  if (repo.reservation) {
    return `Reserved by ${repo.reservation.owner_name}`;
  }
  return repo.images.some((i) => i.in_use) ? 'In use' : 'Not deployed';
};

/** The repository of `image` on `host`, like the backend reads it: `host/web:1` is `web`. */
export const imageRepository = (
  image: string,
  host: string
): string | undefined => {
  if (!host || !image.startsWith(`${host}/`)) {
    return undefined;
  }
  let [path] = image.slice(host.length + 1).split('@');
  const colon = path.lastIndexOf(':');
  if (colon !== -1 && !path.slice(colon).includes('/')) {
    path = path.slice(0, colon);
  }
  return path || undefined;
};

/** Why app `name` may not use `image`: an image of the registry must be its own. */
export const foreignImageError = (
  image: string,
  host: string,
  name: string
): string | undefined => {
  const repo = imageRepository(image.trim(), host);
  return repo !== undefined && repo !== name
    ? `The app ${name} can only use the registry image ${host}/${name}.`
    : undefined;
};
