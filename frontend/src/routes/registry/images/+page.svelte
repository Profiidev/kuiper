<script lang="ts">
  import { invalidate } from '$app/navigation';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import Table from '@profidev/pleiades/components/table/clean-table.svelte';
  import { toast } from '@profidev/pleiades/components/util/general';
  import z from 'zod';
  import {
    type RepositoryInfo,
    releaseReservation
  } from '#lib/client/index.ts';
  import PushButton from '../PushButton.svelte';
  import { columns, repositoryRows } from './table.svelte';

  const { data } = $props();

  let host = $state('');
  let appNames: string[] = $state([]);
  let releasing: RepositoryInfo | undefined = $state();
  let releaseOpen = $state(false);

  $effect(() => {
    data.registry.then((h) => (host = h));
  });
  $effect(() => {
    data.apps.then((a) => (appNames = a.map((app) => app.name)));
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
    <PushButton
      {host}
      name="<app>"
      names={appNames}
      class="ml-auto shrink-0"
      description="Log in with an access token as the password, then push to the name of your app. Without an app the name is reserved for you until you create it."
    />
  </div>
  <Table
    data={rows}
    {columns}
    class="mt-4"
    columnData={{ release: startRelease }}
    searchColumns={['name', 'status']}
  />
</div>
<FormDialog
  title="Release Name"
  description={`This deletes all images of ${releasing?.name} and frees the name for everyone.`}
  confirm="Release"
  confirmVariant="destructive"
  onsubmit={release}
  schema={z.object({})}
  bind:open={releaseOpen}
/>
