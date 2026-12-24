<script lang="ts">
  import FormCheckbox from '@profidev/pleiades/components/form/form-checkbox.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormSwitch from '@profidev/pleiades/components/form/form-switch.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import CardList from '../../apps/fields/CardList.svelte';
  import { newRule } from './schema.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    /** The apps the user can access, a rule names one of them. */
    apps: string[];
    /** Height class of the box the app cards scroll in. */
    height?: string;
  }

  const { apps, height = 'h-64', ...props }: Props = $props();
  const options = $derived(apps.map((app) => ({ label: app, value: app })));
  // the form of one dialog never changes
  // svelte-ignore state_referenced_locally
  const { form } = props.formData;

  const ACTIONS = [
    ['pull', 'Pull'],
    ['push', 'Push'],
    ['delete', 'Delete'],
    ['redeploy', 'Redeploy']
  ] as const;
</script>

<FormSwitch {...props} key="restricted" label="Limit to some apps" />
{#if $form.restricted}
  <CardList
    {...props}
    key="rules"
    label="Apps"
    item="App"
    addLabel="Add app"
    {height}
    newItem={newRule}
  >
    {#snippet head(i)}
      <FormSelect
        {...props}
        key="rules[{i}].app"
        label="App"
        single
        data={options}
      />
    {/snippet}
    {#snippet body(i)}
      <div class="grid grid-cols-2 gap-2 sm:grid-cols-4">
        {#each ACTIONS as [action, label] (action)}
          <FormCheckbox
            {...props}
            key="rules[{i}].{action}"
            {label}
            switchOrder
          />
        {/each}
      </div>
    {/snippet}
  </CardList>
{:else}
  <p class="text-muted-foreground text-sm">
    The token may do everything your account may do with every app.
  </p>
{/if}
