<script lang="ts">
  import BaseForm from '@profidev/pleiades/components/form/base-form.svelte';
  import type { StageProps } from '@profidev/pleiades/components/form/types';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import ChevronDown from '@lucide/svelte/icons/chevron-down';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import * as DropdownMenu from '@profidev/pleiades/components/ui/dropdown-menu';
  import { registryImage } from '#routes/registry/format.ts';
  import AppFields from '../fields/AppFields.svelte';
  import { location, app } from '../schema.svelte';
  import type { CreateData } from './types';

  let {
    initialValue,
    onsubmit,
    footer,
    isLoading,
    data
  }: StageProps<CreateData> = $props();

  const schema = location.extend(app.shape);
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
    <!-- the picker sits in the label row, so the fields keep their width and the step its height -->
    <div class="relative">
      <FormInput {...props} key="name" label="Name" placeholder="my-app" />
      {#if data.registry.names.length > 0}
        <DropdownMenu.Root>
          <DropdownMenu.Trigger>
            {#snippet child({ props: trigger })}
              <Button
                {...trigger}
                variant="link"
                class="absolute top-0 right-0 h-auto cursor-pointer p-0 text-xs"
              >
                Pushed images
                <ChevronDown />
              </Button>
            {/snippet}
          </DropdownMenu.Trigger>
          <DropdownMenu.Content align="end">
            {#each data.registry.names as name (name)}
              <DropdownMenu.Item
                class="cursor-pointer font-mono"
                onclick={() =>
                  props.formData.form.update((value) => ({
                    ...value,
                    image: registryImage(data.registry.host, name),
                    name
                  }))}
              >
                {name}
              </DropdownMenu.Item>
            {/each}
          </DropdownMenu.Content>
        </DropdownMenu.Root>
      {/if}
    </div>
    <AppFields {...props} />
  {/snippet}
</BaseForm>
