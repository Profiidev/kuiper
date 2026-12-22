import type { Port, Principals, ProviderInfo } from '#lib/client/index.ts';

export interface CreateData {
  providers: ProviderInfo[];
  principals?: Principals;
  /** Ports of the first step, for the port selects of later steps. */
  ports: () => Port[];
}
