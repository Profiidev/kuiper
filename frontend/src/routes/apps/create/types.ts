import type {
  Port,
  Principals,
  ProviderInfo,
  StorageClassInfo
} from '#lib/client/index.ts';

export interface CreateData {
  providers: ProviderInfo[];
  storageClasses: StorageClassInfo[];
  /** Registry login secrets of the apps namespace. */
  pullSecrets: string[];
  principals?: Principals;
  /** Ports of the first step, for the port selects of later steps. */
  ports: () => Port[];
}
