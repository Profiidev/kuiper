<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import ConfigFields from '../fields/ConfigFields.svelte';
  import { configStep } from '../schema.svelte';
  import type { CreateData } from './types';

  let { initialValue, onsubmit, footer, isLoading }: StageProps<CreateData> =
    $props();

  const schema = configStep;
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
    <ConfigFields {...props} />
  {/snippet}
</BaseForm>
