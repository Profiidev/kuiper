<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import AdvancedFields from '../fields/AdvancedFields.svelte';
  import { advancedStep } from '../schema.svelte';
  import type { CreateData } from './types';

  let {
    initialValue,
    onsubmit,
    footer,
    isLoading,
    data
  }: StageProps<CreateData> = $props();

  const schema = advancedStep;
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
    <AdvancedFields
      {...props}
      ports={data.ports()}
      pullSecrets={data.pullSecrets}
    />
  {/snippet}
</BaseForm>
