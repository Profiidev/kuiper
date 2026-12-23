import { listRegistryImages } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch }) => ({
  images: listRegistryImages({ fetch }).then(({ data }) => data ?? [])
});
