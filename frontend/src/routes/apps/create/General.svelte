<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSwitch from '@profidev/pleiades/components/form/form-switch.svelte';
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
    <FormInput
      {...props}
      key="namespace"
      label="Namespace"
      placeholder="my-app"
    />
    <FormSwitch
      {...props}
      key="create_namespace"
      label="Create the namespace (deleted with the app)"
    />
    <ContainerFields {...props} />
  {/snippet}
</BaseForm>
