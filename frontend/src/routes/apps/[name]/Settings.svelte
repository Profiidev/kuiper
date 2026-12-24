<script lang="ts">
  import { foreignImageError } from '#routes/registry/format.ts';
  import { goto, invalidate } from '$app/navigation';
  import { secretEdit } from '../spec';
  import * as Tabs from '@profidev/pleiades/components/ui/tabs';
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
    setAppSecrets,
    updateApp
  } from '#lib/client/index.ts';
  import AdvancedFields from '../fields/AdvancedFields.svelte';
  import AppFields from '../fields/AppFields.svelte';
  import ConfigFields from '../fields/ConfigFields.svelte';
  import SecretFields from '../fields/SecretFields.svelte';
  import AccessFields from '../fields/AccessFields.svelte';
  import DataFields from '../fields/DataFields.svelte';
  import OtherErrors from '../fields/OtherErrors.svelte';
  import UnsavedGuard from '../fields/UnsavedGuard.svelte';
  import SecretRows from '../fields/SecretRows.svelte';
  import LoginFields from '../fields/LoginFields.svelte';
  import RoutingFields from '../fields/RoutingFields.svelte';
  import StorageFields from '../fields/StorageFields.svelte';
  import {
    type SettingsForm,
    access,
    advanced,
    app as appSchema,
    configStep,
    data,
    formatData,
    settingsWithSecrets,
    login,
    routing,
    storage,
    reformatData,
    settings
  } from '../schema.svelte';

  const keys = (schema: { shape: object }) => Object.keys(schema.shape);
  const SECTIONS = [
    { id: 'app', keys: keys(appSchema), title: 'App' },
    { id: 'routing', keys: keys(routing), title: 'Routing' },
    { id: 'config', keys: keys(configStep), title: 'Config' },
    { id: 'secrets', keys: ['external', 'generate'], title: 'Secrets' },
    { id: 'storage', keys: keys(storage), title: 'Storage' },
    { id: 'data', keys: keys(data), title: 'Database and S3' },
    { id: 'login', keys: keys(login), title: 'Login and network' },
    { id: 'access', keys: keys(access), title: 'Access' },
    { id: 'advanced', keys: keys(advanced), title: 'Advanced' }
  ];

  interface Props {
    /** Undefined while loading, the form is disabled until then. */
    app?: AppDetails;
    name: string;
    /** Open section, `app` without a url segment. */
    section: string;
    /** Keys of the stored secret values. */
    secrets?: string[];
    providers: ProviderInfo[];
    principals?: Principals;
    storageClasses: StorageClassInfo[];
    pullSecrets: string[];
    /** Host of the built-in registry, empty if it is off. */
    registry: string;
  }

  const {
    app,
    name,
    registry,
    section,
    secrets,
    providers,
    principals,
    pullSecrets,
    storageClasses
  }: Props = $props();

  let saved = $state(0);
  // follows the url, back to it when leaving the section was cancelled
  let active = $derived(section);

  let stored = $derived(secrets ?? []);
  // the secrets section also edits the secret values, saved with the same button
  let schema = $derived(
    section === 'secrets' ? settingsWithSecrets(stored) : settings
  );
  let initialValue = $derived({
    ...(app ? formatData(app.spec) : {}),
    ...(section === 'secrets'
      ? { secrets: stored.map((key) => ({ key, value: '' })) }
      : {})
  });

  const onsubmit = async (
    form: SettingsForm & { secrets?: { key: string; value: string }[] }
  ) => {
    const foreign = foreignImageError(form.image, registry, name);
    if (foreign) {
      return { error: foreign };
    }
    const res = await updateApp({
      body: { spec: reformatData(form) },
      path: { name }
    });
    if (res.error) {
      if (res.response?.status === 409) {
        return { error: 'The app changed meanwhile, reload and try again.' };
      }
      return {
        error:
          res.response?.status === 400
            ? 'Invalid settings, check the image and the values.'
            : 'Failed to save the settings.'
      };
    }
    if (form.secrets) {
      const secretRes = await setAppSecrets({
        body: { values: secretEdit(form.secrets) },
        path: { name }
      });
      if (secretRes.error) {
        return { error: `Failed to save secrets: ${String(secretRes.error)}` };
      }
      await invalidate(`/api/apps/${name}/secrets`);
    }
    toast.success('Saved, the app is being updated.');
    saved += 1;
    // keep the form as it is
    return { error: '' };
  };
</script>

<!-- scrolls on narrow screens without showing a scrollbar -->
<Tabs.Root
  bind:value={active}
  activationMode="manual"
  onValueChange={async (value) => {
    const segment = value === 'app' ? '' : `/${value}`;
    await goto(`/apps/${name}/settings${segment}`, { reset: false });
    active = section;
  }}
>
  <Tabs.List
    class="max-w-full [scrollbar-width:none] justify-start overflow-x-auto overflow-y-hidden"
  >
    {#each SECTIONS as s (s.id)}
      <Tabs.Trigger value={s.id}>{s.title}</Tabs.Trigger>
    {/each}
  </Tabs.List>
</Tabs.Root>
<!-- each section is its own form: switching sections drops unsaved edits -->
<!-- new stored keys rebuild the form: their values become write only -->
{#key [section, stored.join(), Boolean(app)]}
  <!-- fills the page height, the lists grow into it as in the create form -->
  <BaseForm
    class="mt-4 flex flex-1 flex-col lg:max-w-3xl"
    {schema}
    {onsubmit}
    {initialValue}
  >
    {#snippet children({ props: form })}
      {@const props = { ...form, disabled: form.disabled || !app }}
      <section class="flex grow flex-col gap-3">
        {#if section === 'app'}
          <AppFields {...props} />
        {:else if section === 'routing'}
          <RoutingFields {...props} {providers} />
        {:else if section === 'config'}
          <ConfigFields {...props} />
        {:else if section === 'secrets'}
          <SecretRows
            {...props}
            label="Secret values"
            {stored}
            scroll="h-30"
            info="Values are write only. Leave a stored value empty to keep it, type a new one to replace it, remove the row to delete the key."
          />
          <SecretFields {...props} {providers} />
        {:else if section === 'storage'}
          <StorageFields {...props} {storageClasses} />
        {:else if section === 'data'}
          <DataFields {...props} {providers} />
        {:else if section === 'login'}
          <LoginFields {...props} {providers} />
        {:else if section === 'access'}
          {#if principals}
            <AccessFields {...props} {principals} />
          {/if}
        {:else}
          <AdvancedFields {...props} {pullSecrets} />
        {/if}
      </section>
      <UnsavedGuard formData={props.formData} {saved} />
      <OtherErrors
        formData={props.formData}
        hidden={SECTIONS.filter((s) => s.id !== section)}
      />
    {/snippet}
    {#snippet footer({ isLoading, isError })}
      <Button
        class="mt-4 ml-auto cursor-pointer"
        type="submit"
        disabled={isLoading || !app}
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
{/key}
