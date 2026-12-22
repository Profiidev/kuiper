<script lang="ts">
  import { afterNavigate, invalidate } from '$app/navigation';
  import Plus from '@lucide/svelte/icons/plus';
  import Table from '@profidev/pleiades/components/table/clean-table.svelte';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { toast } from '@profidev/pleiades/components/util/general';
  import type { AppInfo, UserInfo } from '#lib/client/index.ts';
  import { Permission } from '#lib/permissions.svelte.ts';
  import DeleteApp from './DeleteApp.svelte';
  import { columns } from './table.svelte';

  const { data } = $props();

  let selected: AppInfo | undefined = $state();
  let deleteOpen = $state(false);
  let user: UserInfo | undefined = $state();

  let canCreate = $derived(
    user?.permissions.includes(Permission.APP_CREATE) ||
      user?.permissions.includes(Permission.APP_ADMIN) ||
      false
  );

  $effect(() => {
    data.user.then((u) => {
      user = u;
    });
  });

  afterNavigate(() => {
    if (!data.error) return;
    toast.error(
      data.error === 'not_found' ? 'App not found' : 'Failed to load app'
    );
    const url = new URL(window.location.href);
    url.searchParams.delete('error');
    window.history.replaceState({}, '', url);
  });

  const startDelete = (app: AppInfo) => {
    selected = app;
    deleteOpen = true;
  };
</script>

<div class="p-4">
  <div class="ml-7 flex items-center md:m-0">
    <h3 class="text-xl font-medium">Apps</h3>
    <Button
      class="ml-auto cursor-pointer"
      href="/apps/create"
      disabled={!canCreate}
    >
      <Plus />
      Create
    </Button>
  </div>
  <Table
    data={data.apps}
    {columns}
    class="mt-4"
    columnData={{ deleteApp: startDelete }}
    searchColumns={['name', 'namespace', 'image']}
  />
</div>
<DeleteApp
  app={selected}
  bind:open={deleteOpen}
  ondeleted={() => invalidate((url) => url.pathname.startsWith('/api/apps'))}
/>
