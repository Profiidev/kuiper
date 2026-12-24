import {
  type TableColumnDef,
  createColumn
} from '@profidev/pleiades/components/table/helpers.svelte';
import { renderComponent } from '@tanstack/svelte-table';
import type { TokenInfo } from '#lib/client/index.ts';
import TokenActions from './TokenActions.svelte';
import { scope } from './schema.svelte';

export const columns = ({
  deleteToken,
  editToken
}: {
  deleteToken: (token: TokenInfo) => void;
  editToken: (token: TokenInfo) => void;
}): TableColumnDef<TokenInfo>[] => [
  createColumn('name', 'Name'),
  createColumn('rules', 'Apps', scope),
  createColumn('created_at', 'Created', (date: Date) => date.toLocaleString()),
  createColumn(
    'last_used_at',
    'Last used',
    (date?: Date | null) => date?.toLocaleString() ?? 'Never'
  ),
  createColumn(
    'expires_at',
    'Expires',
    (date?: Date | null) => date?.toLocaleDateString() ?? 'Never'
  ),
  {
    accessorKey: 'actions',
    cell: ({ row }) =>
      renderComponent(TokenActions, {
        edit: () => editToken(row.original),
        name: row.original.name,
        remove: () => deleteToken(row.original)
      }),
    enableHiding: false,
    header: () => {}
  }
];
