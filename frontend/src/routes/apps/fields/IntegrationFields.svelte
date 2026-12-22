<script lang="ts">
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormSwitch from '@profidev/pleiades/components/form/form-switch.svelte';
  import FormTags from '@profidev/pleiades/components/form/form-tags.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import * as Collapsible from '@profidev/pleiades/components/ui/collapsible';
  import type { Snippet } from 'svelte';
  import type { Principals, ProviderInfo } from '#lib/client/index.ts';
  import {
    DATABASE_DEFAULT_ENV,
    OFF,
    OIDC_DEFAULT_KEYS,
    STORAGE_KEYS,
    providerOptions
  } from '../spec';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    providers: ProviderInfo[];
    principals?: Principals;
  }

  const { providers, principals, ...props }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { form } = props.formData;
  const enabled = (claim: string) => ($form[claim]?.[0] ?? OFF) !== OFF;

  const port = (value: string) =>
    /^\d+$/.test(value) && Number(value) > 0 && Number(value) < 65_536
      ? value
      : undefined;
</script>

{#snippet overrides(title: string, content: Snippet)}
  <Collapsible.Root class="rounded-md border px-3 py-2">
    <Collapsible.Trigger
      class="flex w-full cursor-pointer items-center justify-between text-sm"
    >
      {title}
      <ChevronDown class="size-4" />
    </Collapsible.Trigger>
    <Collapsible.Content class="mt-2 flex flex-col gap-2">
      {@render content()}
    </Collapsible.Content>
  </Collapsible.Root>
{/snippet}

<FormSelect
  {...props}
  key="database"
  label="Database"
  single
  data={providerOptions(providers, 'DatabaseProvider')}
/>
{#if enabled('database')}
  {#snippet databaseOverrides()}
    <RowList
      {...props}
      key="databaseEnv"
      label="Variables (default: {DATABASE_DEFAULT_ENV} with the connection URL)"
      addLabel="Add variable"
      columns="1fr 2fr"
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
  {/snippet}
  {@render overrides('Database variables', databaseOverrides)}
{/if}

<FormSelect
  {...props}
  key="storage"
  label="S3 storage"
  single
  data={providerOptions(providers, 'StorageProvider')}
/>
{#if enabled('storage')}
  {#snippet storageOverrides()}
    <div class="grid gap-2 sm:grid-cols-2">
      {#each STORAGE_KEYS as k (k.field)}
        <FormInput
          {...props}
          key="storageKeys.{k.field}"
          label={k.label}
          placeholder={k.default}
        />
      {/each}
    </div>
  {/snippet}
  {@render overrides('S3 variable names', storageOverrides)}
{/if}

<FormSelect
  {...props}
  key="oidc"
  label="OIDC login"
  single
  data={providerOptions(providers, 'OidcProvider')}
/>
{#if enabled('oidc')}
  <FormTags
    {...props}
    key="oidcGroups"
    label="Groups allowed to log in"
    placeholder="Group name"
  />
  <FormSwitch
    {...props}
    key="forwardAuth"
    label="Require login in front of the app (forward auth)"
  />
  {#snippet oidcOverrides()}
    <FormInput
      {...props}
      key="redirectPath"
      label="Redirect path"
      placeholder="/auth/callback"
    />
    <div class="grid gap-2 sm:grid-cols-2">
      <FormInput
        {...props}
        key="clientIdKey"
        label="Client ID variable"
        placeholder={OIDC_DEFAULT_KEYS.clientIdKey}
      />
      <FormInput
        {...props}
        key="clientSecretKey"
        label="Client secret variable"
        placeholder={OIDC_DEFAULT_KEYS.clientSecretKey}
      />
    </div>
  {/snippet}
  {@render overrides('OIDC settings', oidcOverrides)}
{/if}

<FormSelect
  {...props}
  key="network"
  label="Egress policy"
  single
  data={providerOptions(providers, 'NetworkPolicyProvider')}
/>
{#if enabled('network')}
  <FormTags
    {...props}
    key="egressPorts"
    label="Allowed egress ports"
    placeholder="443"
    validate={port}
  />
{/if}

{#if principals}
  <FormSelect
    {...props}
    key="users"
    label="Users with access"
    data={principals.users.map((u) => ({ label: u.name, value: u.uuid }))}
  />
  <FormSelect
    {...props}
    key="groups"
    label="Groups with access"
    data={principals.groups.map((g) => ({ label: g.name, value: g.uuid }))}
  />
{/if}
