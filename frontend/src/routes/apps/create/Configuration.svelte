<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import FormTextarea from '@profidev/pleiades/components/form/form-textarea.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import ConfigFields from '../fields/ConfigFields.svelte';
  import { config, secretValues } from '../schema.svelte';
  import type { CreateData } from './types';

  let { initialValue, onsubmit, footer, isLoading }: StageProps<CreateData> =
    $props();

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
    <ConfigFields {...props} />
    <FormTextarea
      {...props}
      key="secrets"
      label="Secret values, one KEY=value per line (stored in a Secret, never shown again)"
      placeholder="API_TOKEN=..."
      class="font-mono"
    />
  {/snippet}
</BaseForm>
