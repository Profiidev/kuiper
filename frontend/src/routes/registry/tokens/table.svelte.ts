import {
  type TableColumnDef,
  createColumn
} from '@profidev/pleiades/components/table/helpers.svelte';
import { renderComponent } from '@tanstack/svelte-table';
import type { TokenInfo } from '#lib/client/index.ts';
import DeleteAction from '../DeleteAction.svelte';

export const columns = ({
  deleteToken
}: {
  deleteToken: (token: TokenInfo) => void;
}): TableColumnDef<TokenInfo>[] => [
  createColumn('name', 'Name'),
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
      renderComponent(DeleteAction, {
        label: `Delete ${row.original.name}`,
        remove: () => deleteToken(row.original)
      }),
    enableHiding: false,
    header: () => {}
  }
];
