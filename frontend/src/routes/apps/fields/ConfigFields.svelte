<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormTags from '@profidev/pleiades/components/form/form-tags.svelte';
  import FormTextarea from '@profidev/pleiades/components/form/form-textarea.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { ProviderInfo } from '#lib/client/index.ts';
  import { DEFAULT, providerOptions } from '../spec';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    providers: ProviderInfo[];
  }

  const { providers, ...props }: Props = $props();
</script>

<RowList
  {...props}
  key="env"
  label="Environment variables"
  addLabel="Add variable"
  columns="1fr 1fr"
  newRow={() => ({ key: '', value: '' })}
>
  {#snippet row(i)}
    <FormInput
      {...props}
      key="env[{i}].key"
      aria-label="Name"
      placeholder="NAME"
    />
    <FormInput
      {...props}
      key="env[{i}].value"
      aria-label="Value"
      placeholder="value"
    />
  {/snippet}
</RowList>

<RowList
  {...props}
  key="files"
  label="Config files"
  addLabel="Add file"
  newRow={() => ({ content: '', path: '' })}
>
  {#snippet row(i)}
    <div class="flex flex-col gap-2">
      <FormInput
        {...props}
        key="files[{i}].path"
        aria-label="Mount path"
        placeholder="/etc/app/config.yaml"
      />
      <FormTextarea
        {...props}
        key="files[{i}].content"
        aria-label="Content"
        placeholder="File content"
        class="font-mono"
      />
    </div>
  {/snippet}
</RowList>

<RowList
  {...props}
  key="generate"
  label="Generated secrets (random, created once)"
  addLabel="Add generated secret"
  columns="1fr 8rem"
  newRow={() => ({ key: '', length: undefined })}
>
  {#snippet row(i)}
    <FormInput
      {...props}
      key="generate[{i}].key"
      aria-label="Name"
      placeholder="SECRET_KEY"
    />
    <FormInput
      {...props}
      key="generate[{i}].length"
      aria-label="Length"
      placeholder="Length: 32"
      type="number"
      min={8}
      max={256}
    />
  {/snippet}
</RowList>

<RowList
  {...props}
  key="external"
  label="Secrets from a secret provider"
  addLabel="Add external secret"
  newRow={() => ({ key: '', properties: [], provider: [DEFAULT] })}
>
  {#snippet row(i)}
    <div class="grid gap-2 sm:grid-cols-2">
      <FormInput
        {...props}
        key="external[{i}].key"
        label="Path in the store"
        placeholder="apps/my-app"
      />
      <FormSelect
        {...props}
        key="external[{i}].provider"
        label="Provider"
        single
        data={providerOptions(providers, 'SecretProvider', false)}
      />
      <div class="sm:col-span-2">
        <FormTags
          {...props}
          key="external[{i}].properties"
          label="Keys (all keys if empty)"
          placeholder="KEY"
        />
      </div>
    </div>
  {/snippet}
</RowList>
