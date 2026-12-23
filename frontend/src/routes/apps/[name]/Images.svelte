<script lang="ts">
  import type { ImageInfo } from '#lib/client/index.ts';
  import ImageList from '#routes/registry/ImageList.svelte';
  import PushHelp from '#routes/registry/PushHelp.svelte';

  interface Props {
    name: string;
    images: Promise<ImageInfo[]>;
    registry: Promise<string>;
  }

  const { name, images, registry }: Props = $props();

  let host = $state('');

  $effect(() => {
    registry.then((h) => (host = h));
  });
</script>

{#if host}
  <p class="text-muted-foreground mb-4 text-sm">
    Images of this app in the built-in registry. Images no deploy needs are
    removed after a few days, the running one is kept.
  </p>
  <div class="max-w-3xl">
    <PushHelp {host} {name} />
  </div>
  <ImageList repository={name} {images} class="mt-4" />
{:else}
  <p class="text-muted-foreground text-sm">The built-in registry is off.</p>
{/if}
