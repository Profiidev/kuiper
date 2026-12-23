import { registryInfo } from '#lib/client/index.ts';
import type { LayoutLoad } from './$types';

export const load: LayoutLoad = ({ fetch }) => ({
  // Empty if the registry is off
  registry: registryInfo({ fetch }).then(({ data }) => data?.host ?? '')
});
