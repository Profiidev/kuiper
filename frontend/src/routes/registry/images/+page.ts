import { listApps, listRegistryImages } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch }) => ({
  apps: listApps({ fetch }).then(({ data }) => data ?? []),
  images: listRegistryImages({ fetch }).then(({ data }) => data ?? [])
});
