import {
  type TableColumnDef,
  createColumn
} from '@profidev/pleiades/components/table/helpers.svelte';
import Actions from '@profidev/pleiades/components/table/actions.svelte';
import { renderComponent } from '@tanstack/svelte-table';
import type { AppInfo } from '#lib/client/index.ts';

export const status = (app: Pick<AppInfo, 'ready' | 'reason'>) =>
  app.ready ? 'Ready' : app.reason || 'Pending';

export const columns = ({
  deleteApp
}: {
  deleteApp: (app: AppInfo) => void;
}): TableColumnDef<AppInfo>[] => [
  createColumn('name', 'Name'),
  createColumn('namespace', 'Namespace'),
  createColumn('image', 'Image'),
  {
    accessorFn: status,
    header: 'Status',
    id: 'status'
  },
  createColumn('urls', 'URLs', (urls: string[]) => urls.join(', ') || '-'),
  {
    accessorKey: 'actions',
    cell: ({ row }) =>
      renderComponent(Actions, {
        delete_disabled: false,
        edit: `/apps/${row.original.namespace}/${row.original.name}`,
        edit_disabled: false,
        remove: () => deleteApp(row.original)
      }),
    enableHiding: false,
    header: () => {}
  }
];
