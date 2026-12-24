import { listApps } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch }) => ({
  apps: listApps({ fetch }).then(({ data }) => (data ?? []).map((a) => a.name))
});
