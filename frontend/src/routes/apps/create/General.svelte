<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import ContainerFields from '../fields/ContainerFields.svelte';
  import { container, location } from '../schema.svelte';
  import type { CreateData } from './types';

  let { initialValue, onsubmit, footer, isLoading }: StageProps<CreateData> =
    $props();

  const schema = location.extend(container.shape);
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
    <FormInput {...props} key="name" label="Name" placeholder="my-app" />
    <ContainerFields {...props} />
  {/snippet}
</BaseForm>
