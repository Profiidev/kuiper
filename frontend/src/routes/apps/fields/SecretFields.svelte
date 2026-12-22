<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormTags from '@profidev/pleiades/components/form/form-tags.svelte';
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
  key="generate"
  label="Generated secrets (random, created once)"
  addLabel="Add generated secret"
  columns="1fr 8rem"
  scroll="h-29"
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

<!-- one labelled row per secret keeps the step within one screen -->
<RowList
  {...props}
  key="external"
  label="Secrets from a secret provider"
  addLabel="Add external secret"
  columns="1fr 1fr 1fr"
  labelled
  scroll="h-20"
  newRow={() => ({ key: '', properties: [], provider: [DEFAULT] })}
>
  {#snippet row(i)}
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
    <FormTags
      {...props}
      key="external[{i}].properties"
      label="Keys (all if empty)"
      placeholder="KEY"
    />
  {/snippet}
</RowList>
