import { getAccessToken, listApps } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch, params }) => ({
  apps: listApps({ fetch }).then(({ data }) => (data ?? []).map((a) => a.name)),
  id: params.id,
  tokenRes: getAccessToken({ fetch, path: { id: params.id } })
});
