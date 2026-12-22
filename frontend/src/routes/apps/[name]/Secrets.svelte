<script lang="ts">
  import Save from '@lucide/svelte/icons/save';
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Spinner } from '@profidev/pleiades/components/ui/spinner';
  import { toast } from '@profidev/pleiades/components/util/general';
  import { invalidate } from '$app/navigation';
  import z from 'zod';
  import { setAppSecrets } from '#lib/client/index.ts';
  import SecretRows from '../fields/SecretRows.svelte';
  import UnsavedGuard from '../fields/UnsavedGuard.svelte';
  import { secretEdit } from '../spec';

  interface Props {
    path: { name: string };
    keys: string[];
  }

  const { path, keys }: Props = $props();

  // a new key needs a value, a stored one keeps its value when empty
  const schema = $derived(
    z.object({
      secrets: z
        .array(
          z.object({
            key: z
              .string()
              .trim()
              .regex(
                /^[A-Za-z_][A-Za-z0-9_.-]*$/,
                'Letters, digits and _ . - only'
              ),
            value: z.string()
          })
        )
        .superRefine((rows, ctx) => {
          for (const [i, row] of rows.entries()) {
            if (row.value === '' && !keys.includes(row.key.trim())) {
              ctx.addIssue({
                code: 'custom',
                message: 'Required for a new key',
                path: [i, 'value']
              });
            }
          }
        })
        .default([])
    })
  );

  let saved = $state(0);

  const onsubmit = async (form: {
    secrets: { key: string; value: string }[];
  }) => {
    const res = await setAppSecrets({
      body: { values: secretEdit(form.secrets) },
      path
    });
    if (res.error) {
      return { error: `Failed to save secrets: ${String(res.error)}` };
    }
    toast.success('Secrets saved, the app restarts with them.');
    saved += 1;
    await invalidate(`/api/apps/${path.name}/secrets`);
  };
</script>

<p class="text-muted-foreground mb-2 text-sm">
  Values are write only. Leave a stored value empty to keep it, type a new one
  to replace it, remove the row to delete the key.
</p>
<BaseForm
  {schema}
  {onsubmit}
  initialValue={{ secrets: keys.map((key) => ({ key, value: '' })) }}
>
  {#snippet children({ props })}
    <SecretRows {...props} label="Secret values" stored={keys} />
    <UnsavedGuard formData={props.formData} {saved} />
  {/snippet}
  {#snippet footer({ isLoading })}
    <Button
      class="mt-4 ml-auto cursor-pointer"
      type="submit"
      disabled={isLoading}
    >
      {#if isLoading}<Spinner />{:else}<Save />{/if}
      Save Secrets
    </Button>
  {/snippet}
</BaseForm>
