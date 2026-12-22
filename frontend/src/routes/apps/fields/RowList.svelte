<script lang="ts">
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Badge } from '@profidev/pleiades/components/ui/badge';
  import { ScrollArea } from '@profidev/pleiades/components/ui/scroll-area';
  import { tick, type Snippet } from 'svelte';
  import { arrayProxy } from 'sveltekit-superforms';
  import InfoTip from './InfoTip.svelte';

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
    /** Height class of a box the rows scroll in, so the form keeps its size. */
    scroll?: string;
    /** Explanation behind an info icon next to the label. */
    info?: string;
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
    scroll,
    info,
    row
  }: Props = $props();

  // the path of a list never changes for one instance
  // svelte-ignore state_referenced_locally
  const { values } = arrayProxy(formData, key);

  let list: HTMLElement | null = $state(null);
</script>

<!-- in a flex column with spare height the scroll box grows into it -->
<div
  class="flex flex-col gap-2 {scroll ? 'grow' : ''}"
  role="group"
  aria-label={label}
>
  <div class="flex items-center gap-2">
    <span class="text-sm font-medium">{label}</span>
    <Badge variant="secondary">{$values.length}</Badge>
    {#if info}
      <InfoTip {label} text={info} />
    {/if}
  </div>
  {#snippet rows()}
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
  {/snippet}
  {#if scroll}
    <ScrollArea
      class="grow rounded-2xl border {scroll}"
      bind:viewportRef={list}
    >
      <div class="flex flex-col gap-2 p-2">
        {@render rows()}
      </div>
    </ScrollArea>
  {:else}
    {@render rows()}
  {/if}
  <Button
    type="button"
    variant="outline"
    size="sm"
    class="w-fit cursor-pointer self-end"
    {disabled}
    onclick={async () => {
      $values = [...$values, newRow()];
      await tick();
      list?.scrollTo({ top: list.scrollHeight });
    }}
  >
    <Plus />
    {addLabel}
  </Button>
</div>
