import { getAccessToken } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch, params }) => ({
  id: params.id,
  tokenRes: getAccessToken({ fetch, path: { id: params.id } })
});
