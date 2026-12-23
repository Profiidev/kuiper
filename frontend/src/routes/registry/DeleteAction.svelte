<script lang="ts">
  import Trash from '@lucide/svelte/icons/trash';
  import { Button } from '@profidev/pleiades/components/ui/button';

  const {
    disabled,
    label,
    remove
  }: { disabled?: boolean; label: string; remove: () => void } = $props();
</script>

<div class="mr-1 flex w-full">
  <Button
    size="icon"
    variant="destructive"
    class="ml-auto cursor-pointer"
    aria-label={label}
    {disabled}
    onclick={remove}
  >
    <Trash />
  </Button>
</div>
