<script lang="ts">
  import Save from '@lucide/svelte/icons/save';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Spinner } from '@profidev/pleiades/components/ui/spinner';
  import { toast } from '@profidev/pleiades/components/util/general';
  import {
    type AppDetails,
    type Principals,
    type ProviderInfo,
    updateApp
  } from '#lib/client/index.ts';
  import ConfigFields from '../../fields/ConfigFields.svelte';
  import ContainerFields from '../../fields/ContainerFields.svelte';
  import IntegrationFields from '../../fields/IntegrationFields.svelte';
  import {
    type SettingsForm,
    formatData,
    reformatData,
    settings
  } from '../../schema.svelte';
  import { FieldError } from '../../spec';

  interface Props {
    app: AppDetails;
    providers: ProviderInfo[];
    principals?: Principals;
  }

  const { app, providers, principals }: Props = $props();

  const onsubmit = async (form: SettingsForm) => {
    let spec;
    try {
      spec = reformatData(form);
    } catch (e) {
      return {
        error: (e as Error).message,
        field: e instanceof FieldError ? e.field : undefined
      };
    }
    const res = await updateApp({
      body: { spec },
      path: { name: app.name, namespace: app.namespace }
    });
    if (res.error) {
      if (res.response?.status === 409) {
        return { error: 'The app changed meanwhile, reload and try again.' };
      }
      return { error: `Failed to save: ${String(res.error)}` };
    }
    toast.success('Saved, the app is being updated.');
    // keep the form as it is
    return { error: '' };
  };
</script>

<BaseForm schema={settings} {onsubmit} initialValue={formatData(app.spec)}>
  {#snippet children({ props })}
    <div class="grid gap-x-6 lg:grid-cols-2">
      <div>
        <h4 class="mb-2">Container</h4>
        <ContainerFields {...props} />
        <h4 class="mt-4 mb-2">Configuration</h4>
        <ConfigFields {...props} />
      </div>
      <div>
        <h4 class="mb-2">Integrations and access</h4>
        <IntegrationFields {...props} {providers} {principals} />
      </div>
    </div>
  {/snippet}
  {#snippet footer({ isLoading, isError })}
    <Button
      class="mt-4 ml-auto cursor-pointer"
      type="submit"
      disabled={isLoading}
      variant={isError ? 'destructive' : undefined}
    >
      {#if isLoading}
        <Spinner />
      {:else if isError}
        <RotateCcw />
      {:else}
        <Save />
      {/if}
      {isError ? 'Retry' : 'Save Changes'}
    </Button>
  {/snippet}
</BaseForm>
