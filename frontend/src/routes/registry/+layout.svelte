<script lang="ts">
  import { page } from '$app/state';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';

  const { data, children } = $props();

  // Undefined while loading, empty if the registry is off
  let host: string | undefined = $state();

  $effect(() => {
    data.registry.then((h) => (host = h));
  });
</script>

{#if host === undefined}
  <div class="p-4">
    <Skeleton class="h-64 w-full" />
  </div>
{:else if !host && !page.url.pathname.startsWith('/registry/tokens')}
  <!-- tokens also log in to the webhook, which works without the registry -->
  <div class="p-4">
    <h3 class="ml-7 text-xl font-medium md:m-0">Registry</h3>
    <p class="text-muted-foreground mt-4">
      The built-in registry is not set up. Set <code>REGISTRY_HOST</code> to turn
      it on.
    </p>
  </div>
{:else}
  {@render children()}
{/if}
