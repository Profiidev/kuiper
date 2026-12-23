<script lang="ts">
  import { page } from '$app/state';
  import { ScrollArea } from '@profidev/pleiades/components/ui/scroll-area';
  import { Separator } from '@profidev/pleiades/components/ui/separator';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';

  const { data, children } = $props();

  // Undefined while loading, empty if the registry is off
  let host: string | undefined = $state();

  $effect(() => {
    data.registry.then((h) => (host = h));
  });

  let title = $derived(
    page.url.pathname.startsWith('/registry/tokens')
      ? 'Access Tokens'
      : 'Images'
  );
</script>

<div class="flex h-full min-h-0 w-full flex-col p-4">
  <div class="ml-7 flex items-center md:m-0">
    <h3 class="text-xl font-medium">{title}</h3>
    {#if host}
      <span class="text-muted-foreground ml-3 font-mono text-sm break-all">
        {host}
      </span>
    {/if}
  </div>
  <Separator class="my-4" />
  {#if host === undefined}
    <Skeleton class="h-64 w-full" />
  {:else if !host}
    <p class="text-muted-foreground">
      The built-in registry is not set up. Set <code>REGISTRY_HOST</code> to turn
      it on.
    </p>
  {:else}
    <ScrollArea class="min-h-0 grow">
      {@render children()}
    </ScrollArea>
  {/if}
</div>
