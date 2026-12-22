import type { Principals, ProviderInfo } from '#lib/client/index.ts';

export interface CreateData {
  providers: ProviderInfo[];
  principals?: Principals;
}
