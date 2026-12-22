import { listProviders } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch }) => ({
  providers: listProviders({ fetch }).then(({ data }) => data ?? [])
});
