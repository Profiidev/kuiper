import { listAccessTokens } from '#lib/client/index.ts';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ fetch }) => ({
  tokens: listAccessTokens({ fetch }).then(({ data }) => data ?? [])
});
