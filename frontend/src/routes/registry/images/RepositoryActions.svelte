<script lang="ts">
  import Images from '@lucide/svelte/icons/images';
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import type { RepositoryInfo } from '#lib/client/index.ts';

  const {
    release,
    repository
  }: { release: () => void; repository: RepositoryInfo } = $props();
</script>

<div class="mr-1 flex w-full justify-end gap-2">
  {#if repository.reservation}
    <Button
      size="sm"
      variant="outline"
      class="cursor-pointer"
      href={`/apps/create?reserved=${repository.name}`}
    >
      <Plus />
      Create app
    </Button>
    <Button
      size="icon"
      variant="destructive"
      class="cursor-pointer"
      aria-label={`Release ${repository.name}`}
      onclick={release}
    >
      <Trash />
    </Button>
  {:else}
    <Button
      size="sm"
      variant="outline"
      class="cursor-pointer"
      href={`/apps/${repository.name}/images`}
      aria-label={`Images of ${repository.name}`}
    >
      <Images />
      Images
    </Button>
  {/if}
</div>
