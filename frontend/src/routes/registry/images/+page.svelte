<script lang="ts">
  import { invalidate } from '$app/navigation';
  import Upload from '@lucide/svelte/icons/upload';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import Table from '@profidev/pleiades/components/table/clean-table.svelte';
  import * as Dialog from '@profidev/pleiades/components/ui/dialog';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { toast } from '@profidev/pleiades/components/util/general';
  import z from 'zod';
  import {
    type RepositoryInfo,
    releaseReservation
  } from '#lib/client/index.ts';
  import PushHelp from '../PushHelp.svelte';
  import { columns, repositoryRows } from './table.svelte';

  const { data } = $props();

  let host = $state('');
  let pushOpen = $state(false);
  let releasing: RepositoryInfo | undefined = $state();
  let releaseOpen = $state(false);

  $effect(() => {
    data.registry.then((h) => (host = h));
  });

  let rows = $derived(data.images.then(repositoryRows));

  const startRelease = (repository: RepositoryInfo) => {
    releasing = repository;
    releaseOpen = true;
  };

  const release = async () => {
    if (!releasing) return;
    const res = await releaseReservation({ query: { name: releasing.name } });
    if (res.error) return { error: 'Failed to release the name' };
    toast.success(`Name ${releasing.name} released`);
    await invalidate((url) => url.pathname.startsWith('/api/registry/images'));
  };
</script>

<div class="p-4">
  <div class="ml-7 flex items-center gap-2 md:m-0">
    <div class="min-w-0">
      <h3 class="text-xl font-medium">Images</h3>
      <p class="text-muted-foreground text-sm">
        One repository per app. Pushing before the app exists reserves the name
        for you, images no app needs are removed after a few days.
      </p>
    </div>
    <Button
      class="ml-auto shrink-0 cursor-pointer"
      onclick={() => (pushOpen = true)}
    >
      <Upload />
      Push
    </Button>
  </div>
  <Table
    data={rows}
    {columns}
    class="mt-4"
    columnData={{ release: startRelease }}
    searchColumns={['name', 'status']}
  />
</div>
<Dialog.Root bind:open={pushOpen}>
  <Dialog.Content class="sm:max-w-2xl">
    <Dialog.Header>
      <Dialog.Title>Push an image</Dialog.Title>
      <Dialog.Description>
        Log in with an access token as the password, then push to the name of
        your app. Without an app the name is reserved for you until you create
        it.
      </Dialog.Description>
    </Dialog.Header>
    <PushHelp {host} name="<app>" />
  </Dialog.Content>
</Dialog.Root>
<FormDialog
  title="Release Name"
  description={`This deletes all images of ${releasing?.name} and frees the name for everyone.`}
  confirm="Release"
  confirmVariant="destructive"
  onsubmit={release}
  schema={z.object({})}
  bind:open={releaseOpen}
/>
