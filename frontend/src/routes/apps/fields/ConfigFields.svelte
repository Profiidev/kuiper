<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormTextarea from '@profidev/pleiades/components/form/form-textarea.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import CardList from './CardList.svelte';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
  }

  const props: Props = $props();
</script>

<RowList
  {...props}
  key="env"
  label="Environment variables"
  addLabel="Add variable"
  columns="1fr 1fr"
  scroll="h-40"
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

<CardList
  {...props}
  key="files"
  label="Config files"
  item="File"
  addLabel="Add file"
  height="h-56"
  newItem={() => ({ content: '', path: '' })}
>
  {#snippet head(i)}
    <FormInput
      {...props}
      key="files[{i}].path"
      label="Mount path"
      placeholder="/etc/app/config.yaml"
    />
  {/snippet}
  {#snippet body(i)}
    <FormTextarea
      {...props}
      key="files[{i}].content"
      aria-label="Content"
      placeholder="File content"
      class="font-mono"
    />
  {/snippet}
</CardList>
