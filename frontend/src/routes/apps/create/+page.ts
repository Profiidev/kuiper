import {
  listProviders,
  listPullSecrets,
  listRegistryImages,
  listStorageClasses,
  registryInfo
} from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch, url }) => ({
  providers: listProviders({ fetch }).then(({ data }) => data ?? []),
  pullSecrets: listPullSecrets({ fetch }).then(({ data }) => data ?? []),
  // Names the user pushed before creating their app, empty if the registry is off
  registry: Promise.all([
    registryInfo({ fetch }).then(({ data }) => data?.host ?? ''),
    listRegistryImages({ fetch }).then(({ data }) => data ?? [])
  ]),
  reserved: url.searchParams.get('reserved'),
  storageClasses: listStorageClasses({ fetch }).then(({ data }) => data ?? [])
});
