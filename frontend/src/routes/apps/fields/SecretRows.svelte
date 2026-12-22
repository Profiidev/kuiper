<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    label: string;
    /** Keys with a stored value; an empty value keeps it. */
    stored?: string[];
    /** Height class of a box the rows scroll in. */
    scroll?: string;
    /** Explanation behind an info icon next to the label. */
    info?: string;
  }

  const { label, stored = [], scroll, info, ...props }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { form } = props.formData;
</script>

<RowList
  {...props}
  key="secrets"
  {label}
  addLabel="Add secret"
  columns="1fr 1fr"
  {scroll}
  {info}
  newRow={() => ({ key: '', value: '' })}
>
  {#snippet row(i)}
    <FormInput
      {...props}
      key="secrets[{i}].key"
      aria-label="Name"
      placeholder="NAME"
    />
    <FormInput
      {...props}
      key="secrets[{i}].value"
      aria-label="Value"
      type="password"
      autocomplete="new-password"
      placeholder={stored.includes($form.secrets[i]?.key)
        ? 'Stored, type to replace'
        : 'Value'}
    />
  {/snippet}
</RowList>
