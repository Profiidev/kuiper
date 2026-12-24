<script lang="ts">
  import { afterNavigate, invalidate } from '$app/navigation';
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash';
  import Table from '@profidev/pleiades/components/table/clean-table.svelte';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { toast } from '@profidev/pleiades/components/util/general';
  import z from 'zod';
  import {
    type TokenInfo,
    deleteAccessToken,
    deleteExpiredAccessTokens
  } from '#lib/client/index.ts';
  import { columns } from './table.svelte';

  const { data } = $props();

  let tokens: TokenInfo[] = $state([]);
  let selected: TokenInfo | undefined = $state();
  let deleteOpen = $state(false);
  let deleteExpiredOpen = $state(false);
  let expiredCount = $derived(
    tokens.filter((t) => t.expires_at && t.expires_at <= new Date()).length
  );

  $effect(() => {
    data.tokens.then((t) => (tokens = t));
  });

  let errorToasted = false;
  afterNavigate(() => {
    if (!data.error) return;
    if (!errorToasted) {
      errorToasted = true;
      toast.error(
        data.error === 'not_found' ? 'Token not found' : 'Failed to load token'
      );
    }
    const url = new URL(window.location.href);
    url.searchParams.delete('error');
    window.history.replaceState({}, '', url);
  });

  const refresh = () =>
    invalidate((url) => url.pathname.startsWith('/api/registry/tokens'));

  const remove = async () => {
    if (!selected) return;
    const res = await deleteAccessToken({ path: { id: selected.id } });
    if (res.error) return { error: 'Failed to delete the token' };
    toast.success(`Token ${selected.name} deleted`);
    await refresh();
  };

  const removeExpired = async () => {
    const res = await deleteExpiredAccessTokens();
    if (res.error) return { error: 'Failed to delete the expired tokens' };
    const deleted = res.data?.deleted ?? 0;
    toast.success(
      deleted === 0
        ? 'No expired tokens to delete'
        : `Deleted ${deleted} expired token(s)`
    );
    await refresh();
  };

  const startDelete = (token: TokenInfo) => {
    selected = token;
    deleteOpen = true;
  };
</script>

<div class="p-4">
  <div class="ml-7 flex items-center gap-2 md:m-0">
    <div class="min-w-0">
      <h3 class="text-xl font-medium">Access Tokens</h3>
      <p class="text-muted-foreground text-sm">
        The password for <code>docker login</code> and the redeploy webhook. A token
        can pull, push, delete and redeploy every app you can access, or only the
        apps it is limited to.
      </p>
    </div>
    <Button
      class="ml-auto shrink-0 cursor-pointer"
      variant="destructive"
      disabled={expiredCount === 0}
      onclick={() => (deleteExpiredOpen = true)}
    >
      <Trash />
      Delete Expired
    </Button>
    <Button class="shrink-0 cursor-pointer" href="/registry/tokens/create">
      <Plus />
      Create
    </Button>
  </div>
  <Table
    data={data.tokens}
    {columns}
    class="mt-4"
    columnData={{ deleteToken: startDelete }}
    searchColumns={['name']}
  />
</div>
<FormDialog
  title="Delete Access Token"
  description={`Logins with ${selected?.name} stop working immediately.`}
  confirm="Delete"
  confirmVariant="destructive"
  onsubmit={remove}
  schema={z.object({})}
  bind:open={deleteOpen}
/>
<FormDialog
  title="Delete Expired Tokens"
  description={`Permanently delete ${expiredCount} expired token(s)?`}
  confirm="Delete"
  confirmVariant="destructive"
  onsubmit={removeExpired}
  schema={z.object({})}
  bind:open={deleteExpiredOpen}
/>
