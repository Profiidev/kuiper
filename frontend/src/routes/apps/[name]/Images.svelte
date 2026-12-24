<script lang="ts">
  import type { AppInfo, ImageInfo } from '#lib/client/index.ts';
  import ImageList from '#routes/registry/ImageList.svelte';
  import PushButton from '#routes/registry/PushButton.svelte';

  interface Props {
    name: string;
    apps: Promise<AppInfo[]>;
    images: Promise<ImageInfo[]>;
    registry: Promise<string>;
  }

  const { name, apps, images, registry }: Props = $props();

  let host = $state('');
  let appNames: string[] = $state([]);

  $effect(() => {
    registry.then((h) => (host = h));
  });
  $effect(() => {
    apps.then((a) => (appNames = a.map((app) => app.name)));
  });
</script>

{#if host}
  <div class="mb-4 flex items-center gap-2">
    <p class="text-muted-foreground min-w-0 text-sm">
      Images of this app in the built-in registry. Images no deploy needs are
      removed after a few days, the running one is kept.
    </p>
    <PushButton
      {host}
      {name}
      names={appNames}
      class="ml-auto shrink-0"
      description={`Log in with an access token as the password, then push to ${host}/${name}.`}
    />
  </div>
  <ImageList repository={name} {images} />
{:else}
  <p class="text-muted-foreground text-sm">The built-in registry is off.</p>
{/if}
