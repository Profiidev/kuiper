<script lang="ts">
  import { Separator } from '@profidev/pleiades/components/ui/separator';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';
  import SimpleSidebar from '@profidev/pleiades/components/nav/simple-sidebar.svelte';

  const { data, children } = $props();

  // Undefined while loading, empty if the registry is off
  let host: string | undefined = $state();

  $effect(() => {
    data.registry.then((h) => (host = h));
  });

  const nav = [
    { href: '/registry', title: 'Images' },
    { href: '/registry/tokens', title: 'Access tokens' }
  ];
</script>

<div class="flex h-full min-h-0 w-full flex-col p-4">
  <div class="ml-7 flex items-center md:m-0">
    <h3 class="text-xl font-medium">Registry</h3>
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
    <div class="flex min-h-0 grow flex-col gap-4 lg:flex-row lg:gap-6">
      <aside
        class="shrink-0 [scrollbar-width:none] overflow-x-auto lg:w-40 lg:overflow-visible"
      >
        <SimpleSidebar items={nav} class="" />
      </aside>
      <Separator orientation="horizontal" class="lg:hidden" />
      <Separator orientation="vertical" class="hidden lg:block" />
      <div class="-m-1 flex min-h-0 min-w-0 flex-1 flex-col overflow-auto p-1">
        {@render children()}
      </div>
    </div>
  {/if}
</div>
