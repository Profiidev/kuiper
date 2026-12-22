<script lang="ts">
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import { toast } from '@profidev/pleiades/components/util/general';
  import z from 'zod';
  import { deleteApp } from '#lib/client/index.ts';

  interface Props {
    app?: { namespace: string; name: string };
    open: boolean;
    ondeleted: () => void;
  }

  let { app, open = $bindable(), ondeleted }: Props = $props();
  let isLoading = $state(false);

  const schema = z.object({ confirm: z.string().default('') });

  const onsubmit = async (form: { confirm: string }) => {
    if (!app) return;
    if (form.confirm !== app.name) {
      return {
        error: 'Type the name of the app to confirm',
        field: 'confirm' as const
      };
    }
    const res = await deleteApp({ path: app });
    if (res.error) return { error: 'Failed to delete app' };
    toast.success(`App ${app.name} deleted`);
    ondeleted();
  };
</script>

<FormDialog
  title="Delete App"
  description={`This deletes ${app?.namespace}/${app?.name} with all of its data: volumes, database, bucket and secrets. A namespace Kuiper created for it is deleted too.`}
  confirm="Delete"
  confirmVariant="destructive"
  {onsubmit}
  {schema}
  bind:open
  bind:isLoading
>
  {#snippet children({ props })}
    <FormInput
      {...props}
      key="confirm"
      label={`Type ${app?.name ?? ''} to confirm`}
      autocomplete="off"
    />
  {/snippet}
</FormDialog>
