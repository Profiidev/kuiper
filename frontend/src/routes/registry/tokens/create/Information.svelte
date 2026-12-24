<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import FormExpiry from '../FormExpiry.svelte';
  import { information } from '../schema.svelte';

  let {
    initialValue,
    onsubmit,
    footer,
    isLoading
  }: StageProps<{
    apps: string[];
  }> = $props();

  let form: BaseForm<typeof information> | undefined = $state();

  export const getValue = () => form?.getValue();
</script>

<BaseForm
  schema={information}
  {onsubmit}
  {footer}
  {initialValue}
  bind:this={form}
  bind:isLoading
>
  {#snippet children({ props })}
    <FormInput {...props} key="name" label="Name" placeholder="laptop" />
    <FormExpiry {...props} key="expires" label="Expires" />
  {/snippet}
</BaseForm>
