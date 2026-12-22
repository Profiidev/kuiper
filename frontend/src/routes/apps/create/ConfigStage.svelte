<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import ConfigFields from '../fields/ConfigFields.svelte';
  import SecretRows from '../fields/SecretRows.svelte';
  import { config, secretValues } from '../schema.svelte';
  import type { CreateData } from './types';

  let {
    initialValue,
    onsubmit,
    footer,
    isLoading,
    data
  }: StageProps<CreateData> = $props();

  const schema = config.extend(secretValues.shape);
  let form: BaseForm<typeof schema> | undefined = $state();

  export const getValue = () => form?.getValue();
</script>

<BaseForm
  {schema}
  {onsubmit}
  {footer}
  {initialValue}
  bind:this={form}
  bind:isLoading
>
  {#snippet children({ props })}
    <ConfigFields {...props} providers={data.providers} />
    <SecretRows
      {...props}
      label="Secret values (stored in a Secret, never shown again)"
    />
  {/snippet}
</BaseForm>
