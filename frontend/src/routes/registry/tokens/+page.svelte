<script lang="ts">
  import { invalidate } from '$app/navigation';
  import Plus from '@lucide/svelte/icons/plus';
  import Table from '@profidev/pleiades/components/table/clean-table.svelte';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import * as Dialog from '@profidev/pleiades/components/ui/dialog';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Input } from '@profidev/pleiades/components/ui/input';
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
  import { columns } from './table.svelte';
  import FormExpiry from './FormExpiry.svelte';

  const { data } = $props();

  let createOpen = $state(false);
  let created: string | undefined = $state();
  let selected: TokenInfo | undefined = $state();
  let deleteOpen = $state(false);

  const refresh = () =>
    invalidate((url) => url.pathname.startsWith('/api/registry/tokens'));

  const create = async (form: z.infer<typeof createTokenSchema>) => {
    const res = await createAccessToken({
      body: {
        expires_at: form.expires && endOfDay(form.expires),
        name: form.name
      }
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

<div class="p-4">
  <div class="ml-7 flex items-center gap-2 md:m-0">
    <div class="min-w-0">
      <h3 class="text-xl font-medium">Access Tokens</h3>
      <p class="text-muted-foreground text-sm">
        The password for <code>docker login</code>. A token can pull, push and
        delete the images of every app you can access.
      </p>
    </div>
    <Button
      class="ml-auto shrink-0 cursor-pointer"
      onclick={() => (createOpen = true)}
    >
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
  title="Create Access Token"
  description="The token is shown once after it is created."
  confirm="Create"
  onsubmit={create}
  schema={createTokenSchema}
  bind:open={createOpen}
>
  {#snippet children({ props })}
    <FormInput {...props} key="name" label="Name" placeholder="laptop" />
    <FormExpiry {...props} key="expires" label="Expires" />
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
