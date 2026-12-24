<script lang="ts">
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import { Badge } from '@profidev/pleiades/components/ui/badge';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import * as Card from '@profidev/pleiades/components/ui/card';
  import { ScrollArea } from '@profidev/pleiades/components/ui/scroll-area';
  import { tick, type Snippet } from 'svelte';
  import { arrayProxy } from 'sveltekit-superforms';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    /** Path of the list in the form, e.g. `hosts`. */
    key: string;
    label: string;
    /** Name of one entry, for the remove button. */
    item: string;
    addLabel: string;
    newItem: () => object;
    disabled?: boolean;
    /** Height class of the box the cards scroll in, so the form keeps its size. */
    height: string;
    /** First field of a card, the remove button sits next to it. */
    head: Snippet<[number]>;
    body: Snippet<[number]>;
  }

  const {
    formData,
    key,
    label,
    item,
    addLabel,
    newItem,
    disabled = false,
    height,
    head,
    body
  }: Props = $props();

  // the path of a list never changes for one instance
  // svelte-ignore state_referenced_locally
  const { values } = arrayProxy(formData, key);
  let list: HTMLElement | null = $state(null);
</script>

<!-- in a flex column with spare height the scroll box grows into it -->
<div class="flex min-h-0 grow flex-col gap-3" role="group" aria-label={label}>
  <div class="flex items-center gap-2">
    <span class="text-sm font-medium">{label}</span>
    <Badge variant="secondary">{$values.length}</Badge>
  </div>
  <!-- rounder than the cards by the padding, so the corners run parallel -->
  <ScrollArea class="grow rounded-3xl border {height}" bind:viewportRef={list}>
    <div class="flex flex-col gap-3 p-2">
      {#each $values as _, i (i)}
        <Card.Root class="gap-3 py-4" aria-label="{item} {i + 1}">
          <Card.Content class="flex flex-col gap-3 px-4">
            <div class="grid grid-cols-[1fr_2.25rem] items-start gap-2">
              {@render head(i)}
              <Button
                size="icon"
                type="button"
                variant="destructive"
                class="mt-5.5 cursor-pointer"
                aria-label="Remove {item.toLowerCase()} {i + 1}"
                {disabled}
                onclick={() => {
                  $values = $values.filter((_v: unknown, j: number) => j !== i);
                }}
              >
                <Trash />
              </Button>
            </div>
            {@render body(i)}
          </Card.Content>
        </Card.Root>
      {/each}
    </div>
  </ScrollArea>
  <Button
    type="button"
    variant="outline"
    size="sm"
    class="w-fit cursor-pointer self-end"
    {disabled}
    onclick={async () => {
      $values = [...$values, newItem()];
      await tick();
      list?.scrollTo({ top: list.scrollHeight });
    }}
  >
    <Plus />
    {addLabel}
  </Button>
</div>
