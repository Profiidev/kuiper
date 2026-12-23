import {
  type TableColumnDef,
  createColumn
} from '@profidev/pleiades/components/table/helpers.svelte';
import { renderComponent } from '@tanstack/svelte-table';
import type { RepositoryInfo } from '#lib/client/index.ts';
import { formatSize, repositoryStatus, totalSize } from '../format';
import RepositoryActions from './RepositoryActions.svelte';

/** A repository with the values of its columns. */
export type RepositoryRow = RepositoryInfo & {
  count: number;
  size: number;
  pushed?: Date;
  status: string;
};

export const repositoryRows = (repos: RepositoryInfo[]): RepositoryRow[] =>
  repos.map((repo) => ({
    ...repo,
    count: repo.images.length,
    pushed: repo.images
      .map((i) => i.first_seen)
      .filter((d): d is Date => d instanceof Date)
      .toSorted((a, b) => b.getTime() - a.getTime())[0],
    size: totalSize(repo.images),
    status: repositoryStatus(repo)
  }));

export const columns = ({
  release
}: {
  release: (repo: RepositoryInfo) => void;
}): TableColumnDef<RepositoryRow>[] => [
  createColumn('name', 'Name'),
  createColumn('count', 'Images'),
  createColumn('size', 'Size', formatSize),
  createColumn(
    'pushed',
    'Last push',
    (date?: Date) => date?.toLocaleString() ?? '-'
  ),
  createColumn('status', 'Status'),
  {
    accessorKey: 'actions',
    cell: ({ row }) =>
      renderComponent(RepositoryActions, {
        release: () => release(row.original),
        repository: row.original
      }),
    enableHiding: false,
    header: () => {}
  }
];
