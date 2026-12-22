import {
  listProviders,
  listPullSecrets,
  listStorageClasses
} from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch }) => ({
  providers: listProviders({ fetch }).then(({ data }) => data ?? []),
  pullSecrets: listPullSecrets({ fetch }).then(({ data }) => data ?? []),
  storageClasses: listStorageClasses({ fetch }).then(({ data }) => data ?? [])
});
