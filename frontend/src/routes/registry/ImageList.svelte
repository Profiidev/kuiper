<script lang="ts">
  import { invalidate } from '$app/navigation';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import Table from '@profidev/pleiades/components/table/clean-table.svelte';
  import { toast } from '@profidev/pleiades/components/util/general';
  import z from 'zod';
  import { type ImageInfo, deleteRegistryImage } from '#lib/client/index.ts';
  import { shortDigest } from './format';
  import { type ImageRow, imageColumns, imageRows } from './images.svelte';

  interface Props {
    repository: string;
    images: Promise<ImageInfo[]>;
    class?: string;
  }

  const { repository, images, class: className }: Props = $props();

  let rows = $derived(images.then(imageRows));
  let selected: ImageInfo | undefined = $state();
  let deleteOpen = $state(false);

  const startDelete = (image: ImageInfo) => {
    selected = image;
    deleteOpen = true;
  };

  const remove = async () => {
    if (!selected) return;
    const res = await deleteRegistryImage({
      query: { digest: selected.digest, repository }
    });
    if (res.error) {
      return {
        error:
          res.response?.status === 409
            ? 'The app runs this image'
            : 'Failed to delete the image'
      };
    }
    toast.success('Image deleted');
    await invalidate((url) => url.pathname.startsWith('/api/registry/images'));
  };
</script>

<Table
  data={rows as Promise<ImageRow[] | undefined>}
  columns={imageColumns}
  class={className}
  columnData={{ deleteImage: startDelete }}
  searchColumns={['tags', 'digest']}
/>
<FormDialog
  title="Delete Image"
  description={`This deletes ${repository}@${shortDigest(selected?.digest ?? '')} with all of its tags.`}
  confirm="Delete"
  confirmVariant="destructive"
  onsubmit={remove}
  schema={z.object({})}
  bind:open={deleteOpen}
/>
