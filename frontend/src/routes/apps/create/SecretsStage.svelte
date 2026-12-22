<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import SecretFields from '../fields/SecretFields.svelte';
  import SecretRows from '../fields/SecretRows.svelte';
  import { secretsStep } from '../schema.svelte';
  import type { CreateData } from './types';

  let {
    initialValue,
    onsubmit,
    footer,
    isLoading,
    data
  }: StageProps<CreateData> = $props();

  const schema = secretsStep;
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
    <SecretRows
      {...props}
      label="Secret values (stored in a Secret, never shown again)"
      scroll="h-30"
    />
    <SecretFields {...props} providers={data.providers} />
  {/snippet}
</BaseForm>
