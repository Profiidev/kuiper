<script lang="ts">
  import Pencil from '@lucide/svelte/icons/pencil';
  import Trash from '@lucide/svelte/icons/trash';
  import { Button } from '@profidev/pleiades/components/ui/button';

  const {
    edit,
    name,
    remove
  }: { edit: () => void; name: string; remove: () => void } = $props();
</script>

<div class="mr-1 flex w-full justify-end gap-2">
  <Button
    size="icon"
    variant="outline"
    class="cursor-pointer"
    aria-label="Edit {name}"
    onclick={edit}
  >
    <Pencil />
  </Button>
  <Button
    size="icon"
    variant="destructive"
    class="cursor-pointer"
    aria-label="Delete {name}"
    onclick={remove}
  >
    <Trash />
  </Button>
</div>
