import {
  getApp,
  getAppSecrets,
  getAppWebhook,
  listAppEvents,
  listAppPods,
  listPrincipals,
  listProviders,
  listPullSecrets,
  listStorageClasses
} from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch, params }) => {
  const path = { name: params.name };
  return {
    app: getApp({ fetch, path }),
    events: listAppEvents({ fetch, path }).then(({ data }) => data ?? []),
    path,
    pods: listAppPods({ fetch, path }).then(({ data }) => data ?? []),
    principals: listPrincipals({ fetch }).then(({ data }) => data),
    providers: listProviders({ fetch }).then(({ data }) => data ?? []),
    pullSecrets: listPullSecrets({ fetch }).then(({ data }) => data ?? []),
    secrets: getAppSecrets({ fetch, path }).then(
      ({ data }) => data?.keys ?? []
    ),
    storageClasses: listStorageClasses({ fetch }).then(
      ({ data }) => data ?? []
    ),
    webhook: getAppWebhook({ fetch, path }).then(({ data }) => data)
  };
};
