import { listApps } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch, url }) => ({
  apps: listApps({ fetch }).then(({ data }) => data ?? []),
  error: url.searchParams.get('error')
});
