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
    type StorageClassInfo,
    type ProviderInfo,
    updateApp
  } from '#lib/client/index.ts';
  import AdvancedFields from '../fields/AdvancedFields.svelte';
  import AppFields from '../fields/AppFields.svelte';
  import ConfigFields from '../fields/ConfigFields.svelte';
  import SecretFields from '../fields/SecretFields.svelte';
  import AccessFields from '../fields/AccessFields.svelte';
  import DataFields from '../fields/DataFields.svelte';
  import LoginFields from '../fields/LoginFields.svelte';
  import RoutingFields from '../fields/RoutingFields.svelte';
  import StorageFields from '../fields/StorageFields.svelte';
  import {
    type SettingsForm,
    formatData,
    reformatData,
    settings
  } from '../schema.svelte';

  interface Props {
    app: AppDetails;
    providers: ProviderInfo[];
    principals?: Principals;
    storageClasses: StorageClassInfo[];
    pullSecrets: string[];
  }

  const { app, providers, principals, pullSecrets, storageClasses }: Props =
    $props();

  const onsubmit = async (form: SettingsForm) => {
    const res = await updateApp({
      body: { spec: reformatData(form) },
      path: { name: app.name }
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
    <div class="grid gap-x-8 gap-y-6 lg:grid-cols-2">
      <section class="grid content-start gap-3">
        <h4>App</h4>
        <AppFields {...props} />
      </section>
      <section class="grid content-start gap-3">
        <h4>Routing</h4>
        <RoutingFields {...props} {providers} />
      </section>
      <section class="grid content-start gap-3">
        <h4>Config</h4>
        <ConfigFields {...props} />
      </section>
      <section class="grid content-start gap-3">
        <h4>Secrets</h4>
        <SecretFields {...props} {providers} />
      </section>
      <section class="grid content-start gap-3">
        <h4>Storage</h4>
        <StorageFields {...props} {storageClasses} />
      </section>
      <section class="grid content-start gap-3">
        <h4>Database and S3</h4>
        <DataFields {...props} {providers} />
      </section>
      <section class="grid content-start gap-3">
        <h4>Login and network</h4>
        <LoginFields {...props} {providers} />
      </section>
      <section class="grid content-start gap-3">
        <h4>Access</h4>
        {#if principals}
          <AccessFields {...props} {principals} />
        {/if}
      </section>
      <section class="grid content-start gap-3">
        <h4>Advanced</h4>
        <AdvancedFields {...props} {pullSecrets} />
      </section>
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
