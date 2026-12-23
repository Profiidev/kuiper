import type {
  Port,
  ProviderInfo,
  StorageClassInfo
} from '#lib/client/index.ts';

export interface CreateData {
  providers: ProviderInfo[];
  storageClasses: StorageClassInfo[];
  /** Registry login secrets of the apps namespace. */
  pullSecrets: string[];
  /** Ports of the first step, for the port selects of later steps. */
  ports: () => Port[];
  /** Host of the built-in registry and the names the user reserved there by pushing. */
  registry: { host: string; names: string[] };
}
