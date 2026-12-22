<script lang="ts">
  import Save from '@lucide/svelte/icons/save';
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import FormTextarea from '@profidev/pleiades/components/form/form-textarea.svelte';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Spinner } from '@profidev/pleiades/components/ui/spinner';
  import { toast } from '@profidev/pleiades/components/util/general';
  import { invalidate } from '$app/navigation';
  import z from 'zod';
  import { setAppSecrets } from '#lib/client/index.ts';
  import { parseSecretEdit } from '../../spec';

  interface Props {
    path: { namespace: string; name: string };
    keys: string[];
  }

  const { path, keys }: Props = $props();

  const schema = z.object({ secrets: z.string().default('') });

  const onsubmit = async (form: { secrets: string }) => {
    let values;
    try {
      values = parseSecretEdit(form.secrets);
    } catch (e) {
      return { error: (e as Error).message, field: 'secrets' as const };
    }
    const res = await setAppSecrets({ body: { values }, path });
    if (res.error)
      return { error: `Failed to save secrets: ${String(res.error)}` };
    toast.success('Secrets saved, the app restarts with them.');
    await invalidate(`/api/apps/${path.namespace}/${path.name}/secrets`);
  };
</script>

<p class="text-muted-foreground mb-2 text-sm">
  Values are write only. A line with only a key keeps the stored value, <code>
    KEY=value
  </code>
  sets a new one, removing the line deletes the key.
</p>
<BaseForm {schema} {onsubmit} initialValue={{ secrets: keys.join('\n') }}>
  {#snippet children({ props })}
    <FormTextarea
      {...props}
      key="secrets"
      label="Secret values"
      class="min-h-40 font-mono"
    />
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
