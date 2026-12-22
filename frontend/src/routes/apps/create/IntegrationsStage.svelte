<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import IntegrationFields from '../fields/IntegrationFields.svelte';
  import { integrationsStep } from '../schema.svelte';
  import type { CreateData } from './types';

  let {
    initialValue,
    onsubmit,
    footer,
    isLoading,
    data
  }: StageProps<CreateData> = $props();

  const schema = integrationsStep;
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
    <IntegrationFields
      {...props}
      providers={data.providers}
      principals={data.principals}
    />
  {/snippet}
</BaseForm>
