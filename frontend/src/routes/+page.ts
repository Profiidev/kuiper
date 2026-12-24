import {
  listAccessTokens,
  listApps,
  listRecentDeploys,
  listRegistryImages,
  registryInfo
} from '#lib/client/index.ts';
import type { PageLoad } from './$types';
import { listOf } from './overview';

// Kubernetes off answers 503, the registry off 404
const K8S_OFF = 503;
const REGISTRY_OFF = 404;

export const load: PageLoad = ({ fetch }) => ({
  apps: listApps({ fetch }).then((res) => listOf(res, K8S_OFF)),
  deploys: listRecentDeploys({ fetch }).then((res) => listOf(res, K8S_OFF)),
  images: listRegistryImages({ fetch }).then((res) =>
    listOf(res, REGISTRY_OFF)
  ),
  // Empty if the registry is off
  registry: registryInfo({ fetch }).then(({ data }) => data?.host ?? ''),
  tokens: listAccessTokens({ fetch }).then(({ data }) => data)
});
