<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { ProviderInfo } from '#lib/client/index.ts';
  import {
    DATABASE_DEFAULT_ENV,
    OFF,
    STORAGE_KEYS,
    providerOptions
  } from '../spec';
  import InfoTip from './InfoTip.svelte';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    providers: ProviderInfo[];
  }

  const { providers, ...props }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { form } = props.formData;
  const enabled = (claim: string) => ($form[claim]?.[0] ?? OFF) !== OFF;
</script>

<FormSelect
  {...props}
  key="database"
  label="Database"
  single
  data={providerOptions(providers, 'DatabaseProvider')}
/>
{#if enabled('database')}
  <RowList
    {...props}
    key="databaseEnv"
    label="Database variables"
    info="Each row sets one environment variable to a template the database operator fills in with {'{{ .Username }}'}, {'{{ .Password }}'}, {'{{ .Hostname }}'}, {'{{ .Port }}'} and {'{{ .Database }}'}. Without rows the variables of the database provider are used, or {DATABASE_DEFAULT_ENV} with a PostgreSQL connection URL. Name and template are required."
    addLabel="Add variable"
    columns="1fr 2fr"
    scroll="h-20"
    newRow={() => ({ key: '', value: '' })}
  >
    {#snippet row(i)}
      <FormInput
        {...props}
        key="databaseEnv[{i}].key"
        aria-label="Name"
        placeholder={DATABASE_DEFAULT_ENV}
      />
      <FormInput
        {...props}
        key="databaseEnv[{i}].value"
        aria-label="Template"
        placeholder="postgresql://{'{{ .Username }}'}:..."
      />
    {/snippet}
  </RowList>
{/if}

<FormSelect
  {...props}
  key="storage"
  label="S3 storage"
  single
  data={providerOptions(providers, 'StorageProvider')}
/>
{#if enabled('storage')}
  <div class="flex items-center gap-2">
    <span class="text-sm font-medium">S3 variable names</span>
    <InfoTip
      label="S3 variable names"
      text="Names of the environment variables that get the bucket credentials and address. An empty name keeps the name the storage provider sets, else the default shown in the field."
    />
  </div>
  <div class="grid gap-2 sm:grid-cols-4">
    {#each STORAGE_KEYS as k (k.field)}
      <FormInput
        {...props}
        key="storageKeys.{k.field}"
        label={k.label}
        placeholder={k.default}
      />
    {/each}
  </div>
{/if}
