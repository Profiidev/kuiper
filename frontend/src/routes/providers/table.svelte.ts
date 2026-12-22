import {
  type TableColumnDef,
  createColumn
} from '@profidev/pleiades/components/table/helpers.svelte';
import type { ProviderInfo } from '#lib/client/index.ts';

/** `DatabaseProvider` as `Database`. */
export const category = (kind: string) => kind.replace(/Provider$/, '');

export const columns = (): TableColumnDef<ProviderInfo>[] => [
  createColumn('name', 'Name'),
  createColumn('kind', 'Category', category),
  createColumn('variant', 'Type'),
  createColumn('default', 'Default', (d: boolean) => (d ? 'Yes' : '')),
  createColumn('ready', 'Ready', (r: boolean) => (r ? 'Yes' : 'No')),
  createColumn('reason', 'Reason'),
  createColumn('message', 'Message')
];
