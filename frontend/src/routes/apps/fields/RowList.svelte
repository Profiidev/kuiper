<script lang="ts">
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import type { Snippet } from 'svelte';
  import { arrayProxy } from 'sveltekit-superforms';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    /** Path of the list in the form, e.g. `ports` or `hosts[0].paths`. */
    key: string;
    label: string;
    addLabel: string;
    newRow: () => object;
    disabled?: boolean;
    /** Grid columns of a row, the trash button gets an extra column. */
    columns?: string;
    /** The row fields have visible labels, so the trash button moves down. */
    labelled?: boolean;
    row: Snippet<[number]>;
  }

  const {
    formData,
    key,
    label,
    addLabel,
    newRow,
    disabled = false,
    columns = '1fr',
    labelled = false,
    row
  }: Props = $props();

  // the path of a list never changes for one instance
  // svelte-ignore state_referenced_locally
  const { values } = arrayProxy(formData, key);
</script>

<div class="flex flex-col gap-2" role="group" aria-label={label}>
  <span class="text-sm font-medium">{label}</span>
  {#each $values as _, i (i)}
    <div
      class="grid items-start gap-2"
      style:grid-template-columns="{columns} 2.25rem"
      role="group"
      aria-label="{label} {i + 1}"
    >
      {@render row(i)}
      <Button
        size="icon"
        type="button"
        variant="destructive"
        class="cursor-pointer {labelled ? 'mt-5.5' : 'mt-0.5'}"
        aria-label="Remove {label} {i + 1}"
        {disabled}
        onclick={() => {
          $values = $values.filter((_v: unknown, j: number) => j !== i);
        }}
      >
        <Trash />
      </Button>
    </div>
  {/each}
  <Button
    type="button"
    variant="outline"
    size="sm"
    class="w-fit cursor-pointer"
    {disabled}
    onclick={() => {
      $values = [...$values, newRow()];
    }}
  >
    <Plus />
    {addLabel}
  </Button>
</div>
