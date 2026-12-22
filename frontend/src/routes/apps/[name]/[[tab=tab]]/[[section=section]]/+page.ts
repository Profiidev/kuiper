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
import { error } from '@sveltejs/kit';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch, params }) => {
  // Sections only exist on the settings tab
  if (params.section && params.tab !== 'settings') {
    error(404, 'Not found');
  }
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
