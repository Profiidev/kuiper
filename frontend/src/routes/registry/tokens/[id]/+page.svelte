<script lang="ts">
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Save from '@lucide/svelte/icons/save';
  import Trash from '@lucide/svelte/icons/trash';
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import type { FormValue } from '@profidev/pleiades/components/form/types';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Input } from '@profidev/pleiades/components/ui/input';
  import { Label } from '@profidev/pleiades/components/ui/label';
  import { Separator } from '@profidev/pleiades/components/ui/separator';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';
  import { Spinner } from '@profidev/pleiades/components/ui/spinner';
  import { CopyButton } from '@profidev/pleiades/components/ui-extra/copy-button';
  import { toast } from '@profidev/pleiades/components/util/general';
  import { goto } from '$app/navigation';
  import { onMount } from 'svelte';
  import z from 'zod';
  import {
    type TokenInfo,
    deleteAccessToken,
    regenerateAccessToken,
    updateAccessToken
  } from '#lib/client/index.ts';
  import FormExpiry from '../FormExpiry.svelte';
  import FormRules from '../FormRules.svelte';
  import {
    NEW_TOKEN_KEY,
    formatData,
    reformatData,
    tokenSettings
  } from '../schema.svelte';

  const { data } = $props();

  let info: TokenInfo | undefined = $state();
  // The secret, only known right after create or regenerate
  let token: string | undefined = $state();
  let apps: string[] = $state([]);
  let deleteOpen = $state(false);
  let regenerateOpen = $state(false);
  let isLoading = $state(false);
  let form: BaseForm<typeof tokenSettings> | undefined = $state();
  let readonly = $derived(!info);

  onMount(() => {
    const created = sessionStorage.getItem(NEW_TOKEN_KEY);
    if (created) {
      token = created;
      sessionStorage.removeItem(NEW_TOKEN_KEY);
    }
  });

  $effect(() => {
    data.apps.then((a) => (apps = a));
  });

  $effect(() => {
    data.tokenRes.then((res) => {
      if (!res.data) {
        goto(
          `/registry/tokens?error=${res.response?.status === 404 ? 'not_found' : 'other'}`
        );
        return;
      }
      info = res.data;
      form?.setValue(formatData(res.data));
    });
  });

  const onsubmit = async (value: FormValue<typeof tokenSettings>) => {
    if (!info) return;
    const res = await updateAccessToken({
      body: reformatData(value),
      path: { id: info.id }
    });
    if (!res.data) return { error: 'Failed to update the token' };
    info = res.data;
    toast.success(`Token ${info.name} updated`);
    // do not trigger form reset
    return { error: '' };
  };

  const remove = async () => {
    if (!info) return;
    isLoading = true;
    const res = await deleteAccessToken({ path: { id: info.id } });
    isLoading = false;
    if (res.error) return { error: 'Failed to delete the token' };
    toast.success(`Token ${info.name} deleted`);
    setTimeout(() => goto('/registry/tokens'));
  };

  const regenerate = async () => {
    if (!info) return;
    isLoading = true;
    const res = await regenerateAccessToken({ path: { id: info.id } });
    isLoading = false;
    if (!res.data) return { error: 'Failed to regenerate the token' };
    token = res.data.token;
    toast.success(
      `Token ${info.name} regenerated, the old one no longer works`
    );
  };
</script>

<div class="flex h-full max-h-screen min-h-0 w-full flex-col space-y-6 p-4">
  <div class="mt-1! mb-0 ml-7 flex items-center md:m-0">
    <Button
      size="icon"
      variant="ghost"
      href="/registry/tokens"
      class="mr-2"
      aria-label="Back to the tokens"
    >
      <ArrowLeft class="size-5" />
    </Button>
    <h3 class="flex text-xl font-medium">
      Token:
      {#if !info}
        <Skeleton class="ml-2 h-7 w-20" />
      {:else}
        <span class="ml-1">{info.name}</span>
      {/if}
    </h3>
    <Button
      class="ml-auto cursor-pointer"
      variant="destructive"
      disabled={readonly}
      onclick={() => (deleteOpen = true)}
    >
      <Trash />
      Delete
    </Button>
  </div>
  <Separator class="my-4" />
  <div class="flex min-h-0 grow flex-col">
    <h4 class="mb-2">Settings</h4>
    <BaseForm
      class="flex min-h-0 grow flex-col"
      schema={tokenSettings}
      {onsubmit}
      bind:this={form}
    >
      {#snippet children({ props })}
        <!-- only the rules scroll, the rest of the page stays in place -->
        <div
          class="grid min-h-0 grow grid-cols-1 grid-rows-[auto_minmax(0,1fr)] gap-4 lg:grid-cols-[1fr_auto_1fr] lg:grid-rows-[minmax(0,1fr)]"
        >
          <div>
            <FormInput
              {...props}
              key="name"
              label="Name"
              placeholder="laptop"
              disabled={readonly}
            />
            <FormExpiry
              {...props}
              key="expires"
              label="Expires"
              disabled={readonly}
            />
            <Label class="mt-2" for="token-secret">
              Token
              {#if token}
                <span class="text-destructive">(Can not be viewed again!)</span>
              {/if}
            </Label>
            <div class="mt-2 flex gap-2">
              {#if token}
                <Input
                  id="token-secret"
                  aria-label="Token"
                  readonly
                  value={token}
                  class="font-mono"
                />
                <CopyButton text={token} />
              {:else}
                <Input
                  id="token-secret"
                  aria-label="Token"
                  readonly
                  value="Can not be viewed."
                  class="text-destructive"
                />
              {/if}
              <Button
                variant="destructive"
                class="cursor-pointer"
                disabled={readonly}
                onclick={() => (regenerateOpen = true)}
              >
                <RotateCcw />
                Regenerate
              </Button>
            </div>
          </div>
          <Separator orientation="vertical" class="hidden lg:block" />
          <div class="flex min-h-0 flex-col gap-4">
            <FormRules
              {...props}
              {apps}
              disabled={readonly}
              height="h-0 min-h-48"
            />
          </div>
        </div>
      {/snippet}
      {#snippet footer({
        isLoading: saving,
        isError
      }: {
        isLoading: boolean;
        isError: boolean;
      })}
        <div class="mt-4 flex w-full">
          <Button
            class="ml-auto cursor-pointer"
            type="submit"
            disabled={saving || readonly}
            variant={isError ? 'destructive' : undefined}
          >
            {#if saving}
              <Spinner />
            {:else if isError}
              <RotateCcw />
            {:else}
              <Save />
            {/if}
            {isError ? 'Retry' : 'Save Changes'}
          </Button>
        </div>
      {/snippet}
    </BaseForm>
  </div>
</div>
<FormDialog
  title="Delete Access Token"
  description={`Logins with ${info?.name} stop working immediately.`}
  confirm="Delete"
  confirmVariant="destructive"
  onsubmit={remove}
  bind:open={deleteOpen}
  bind:isLoading
  schema={z.object({})}
/>
<FormDialog
  title="Regenerate Access Token"
  description={`The current secret of ${info?.name} stops working immediately.`}
  confirm="Regenerate"
  confirmVariant="destructive"
  onsubmit={regenerate}
  bind:open={regenerateOpen}
  bind:isLoading
  schema={z.object({})}
/>
