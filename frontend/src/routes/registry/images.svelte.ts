import {
  type TableColumnDef,
  createColumn
} from '@profidev/pleiades/components/table/helpers.svelte';
import { renderComponent } from '@tanstack/svelte-table';
import type { ImageInfo } from '#lib/client/index.ts';
import DeleteAction from './DeleteAction.svelte';
import { formatSize, imageStatus, shortDigest } from './format';

/** An image with its cleanup status as text, for the status column. */
export type ImageRow = ImageInfo & { status: string };

export const imageRows = (images: ImageInfo[]): ImageRow[] =>
  images.map((image) => ({ ...image, status: imageStatus(image) }));

/** The images of one repository, on the app page and for reserved names. */
export const imageColumns = ({
  deleteImage
}: {
  deleteImage: (image: ImageInfo) => void;
}): TableColumnDef<ImageRow>[] => [
  createColumn('tags', 'Tags', (tags: string[]) => tags.join(', ') || '-'),
  createColumn('digest', 'Digest', shortDigest),
  createColumn('size', 'Size', formatSize),
  createColumn(
    'first_seen',
    'Pushed',
    (date?: Date | null) => date?.toLocaleString() ?? '-'
  ),
  createColumn('status', 'Status'),
  {
    accessorKey: 'actions',
    cell: ({ row }) =>
      renderComponent(DeleteAction, {
        // The cleanup protects the running image, deleting it would break the app
        disabled: row.original.in_use,
        label: `Delete ${shortDigest(row.original.digest)}`,
        remove: () => deleteImage(row.original)
      }),
    enableHiding: false,
    header: () => {}
  }
];
