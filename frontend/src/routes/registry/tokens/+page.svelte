<script lang="ts">
  import { invalidate } from '$app/navigation';
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import * as Dialog from '@profidev/pleiades/components/ui/dialog';
  import * as Table from '@profidev/pleiades/components/ui/table';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Input } from '@profidev/pleiades/components/ui/input';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';
  import { CopyButton } from '@profidev/pleiades/components/ui-extra/copy-button';
  import { toast } from '@profidev/pleiades/components/util/general';
  import z from 'zod';
  import {
    type TokenInfo,
    createAccessToken,
    deleteAccessToken
  } from '#lib/client/index.ts';
  import { endOfDay } from '../format';
  import { createTokenSchema } from './schema.svelte';

  const { data } = $props();

  let tokens: TokenInfo[] | undefined = $state();
  let createOpen = $state(false);
  let created: string | undefined = $state();
  let selected: TokenInfo | undefined = $state();
  let deleteOpen = $state(false);

  $effect(() => {
    data.tokens.then((d) => (tokens = d));
  });

  const refresh = () =>
    invalidate((url) => url.pathname.startsWith('/api/registry/tokens'));

  const create = async (form: z.infer<typeof createTokenSchema>) => {
    const res = await createAccessToken({
      body: { expires_at: endOfDay(form.expires), name: form.name }
    });
    if (res.error || !res.data) return { error: 'Failed to create the token' };
    created = res.data.token;
    await refresh();
  };

  const remove = async () => {
    if (!selected) return;
    const res = await deleteAccessToken({ path: { id: selected.id } });
    if (res.error) return { error: 'Failed to delete the token' };
    toast.success(`Token ${selected.name} deleted`);
    await refresh();
  };

  const startDelete = (token: TokenInfo) => {
    selected = token;
    deleteOpen = true;
  };
</script>

<div class="grid gap-4">
  <div class="flex flex-wrap items-center gap-2">
    <p class="text-muted-foreground text-sm">
      Access tokens are the password for <code>docker login</code>. They can
      pull, push and delete images of every app you can access.
    </p>
    <Button class="ml-auto cursor-pointer" onclick={() => (createOpen = true)}>
      <Plus />
      Create
    </Button>
  </div>
  {#if !tokens}
    <Skeleton class="h-32 w-full" />
  {:else}
    <Table.Root>
      <Table.Header>
        <Table.Row>
          <Table.Head>Name</Table.Head>
          <Table.Head>Created</Table.Head>
          <Table.Head>Last used</Table.Head>
          <Table.Head>Expires</Table.Head>
          <Table.Head></Table.Head>
        </Table.Row>
      </Table.Header>
      <Table.Body>
        {#each tokens as token (token.id)}
          <Table.Row>
            <Table.Cell class="break-all">{token.name}</Table.Cell>
            <Table.Cell>{token.created_at.toLocaleString()}</Table.Cell>
            <Table.Cell>
              {token.last_used_at?.toLocaleString() ?? 'Never'}
            </Table.Cell>
            <Table.Cell>
              {token.expires_at?.toLocaleDateString() ?? 'Never'}
            </Table.Cell>
            <Table.Cell class="text-right">
              <Button
                size="icon"
                variant="destructive"
                class="cursor-pointer"
                aria-label={`Delete ${token.name}`}
                onclick={() => startDelete(token)}
              >
                <Trash />
              </Button>
            </Table.Cell>
          </Table.Row>
        {:else}
          <Table.Row>
            <Table.Cell colspan={5} class="text-muted-foreground">
              No access tokens
            </Table.Cell>
          </Table.Row>
        {/each}
      </Table.Body>
    </Table.Root>
  {/if}
</div>
<FormDialog
  title="Create Access Token"
  description="The token is shown once after it is created."
  confirm="Create"
  onsubmit={create}
  schema={createTokenSchema}
  bind:open={createOpen}
>
  {#snippet children({ props })}
    <FormInput {...props} key="name" label="Name" placeholder="laptop" />
    <FormInput
      {...props}
      key="expires"
      label="Expires (optional)"
      type="date"
    />
  {/snippet}
</FormDialog>
<Dialog.Root
  open={created !== undefined}
  onOpenChange={(open) => {
    if (!open) created = undefined;
  }}
>
  <Dialog.Content>
    <Dialog.Header>
      <Dialog.Title>Access token created</Dialog.Title>
      <Dialog.Description>
        Copy it now, it is not shown again.
      </Dialog.Description>
    </Dialog.Header>
    <div class="flex min-w-0 gap-2">
      <Input
        readonly
        value={created}
        class="font-mono"
        aria-label="Access token"
      />
      <CopyButton text={created ?? ''} />
    </div>
  </Dialog.Content>
</Dialog.Root>
<FormDialog
  title="Delete Access Token"
  description={`Logins with ${selected?.name} stop working immediately.`}
  confirm="Delete"
  confirmVariant="destructive"
  onsubmit={remove}
  schema={z.object({})}
  bind:open={deleteOpen}
/>
