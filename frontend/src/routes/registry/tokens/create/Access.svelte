<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import FormRules from '../FormRules.svelte';
  import { rulesSchema } from '../schema.svelte';

  let {
    initialValue,
    onsubmit,
    footer,
    isLoading,
    data
  }: StageProps<{ apps: string[] }> = $props();

  let form: BaseForm<typeof rulesSchema> | undefined = $state();

  export const getValue = () => form?.getValue();
</script>

<BaseForm
  schema={rulesSchema}
  {onsubmit}
  {footer}
  {initialValue}
  bind:this={form}
  bind:isLoading
>
  {#snippet children({ props })}
    <FormRules {...props} apps={data.apps} />
  {/snippet}
</BaseForm>
