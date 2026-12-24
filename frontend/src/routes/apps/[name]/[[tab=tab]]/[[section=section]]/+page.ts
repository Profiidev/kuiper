import {
  getApp,
  getAppSecrets,
  getAppWebhook,
  listAppEvents,
  listAppPods,
  listApps,
  listPrincipals,
  listProviders,
  listPullSecrets,
  listRegistryImages,
  listStorageClasses,
  registryInfo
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
    apps: listApps({ fetch }).then(({ data }) => data ?? []),
    events: listAppEvents({ fetch, path }).then(({ data }) => data ?? []),
    images: listRegistryImages({ fetch }).then(
      ({ data }) => data?.find((r) => r.name === params.name)?.images ?? []
    ),
    path,
    pods: listAppPods({ fetch, path }).then(({ data }) => data ?? []),
    principals: listPrincipals({ fetch }).then(({ data }) => data),
    providers: listProviders({ fetch }).then(({ data }) => data ?? []),
    pullSecrets: listPullSecrets({ fetch }).then(({ data }) => data ?? []),
    // Empty if the registry is off
    registry: registryInfo({ fetch }).then(({ data }) => data?.host ?? ''),
    secrets: getAppSecrets({ fetch, path }).then(
      ({ data }) => data?.keys ?? []
    ),
    storageClasses: listStorageClasses({ fetch }).then(
      ({ data }) => data ?? []
    ),
    webhook: getAppWebhook({ fetch, path }).then(({ data }) => data)
  };
};
