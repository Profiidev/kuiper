import {
  listPrincipals,
  listProviders,
  listPullSecrets,
  listStorageClasses
} from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch }) => ({
  principals: listPrincipals({ fetch }).then(({ data }) => data),
  providers: listProviders({ fetch }).then(({ data }) => data ?? []),
  pullSecrets: listPullSecrets({ fetch }).then(({ data }) => data ?? []),
  storageClasses: listStorageClasses({ fetch }).then(({ data }) => data ?? [])
});
