<script lang="ts">
  import { goto, invalidate } from '$app/navigation';
  import { page } from '$app/state';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import Trash from '@lucide/svelte/icons/trash';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Separator } from '@profidev/pleiades/components/ui/separator';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';
  import SimpleSidebar from '@profidev/pleiades/components/nav/simple-sidebar.svelte';
  import { toast } from '@profidev/pleiades/components/util/general';
  import {
    type AppDetails,
    type EventInfo,
    type PodInfo,
    type Principals,
    type StorageClassInfo,
    type ProviderInfo,
    type Webhook as WebhookInfo,
    redeployApp
  } from '#lib/client/index.ts';
  import DeleteApp from '../../../DeleteApp.svelte';
  import Deploys from '../../Deploys.svelte';
  import Images from '../../Images.svelte';
  import Logs from '../../Logs.svelte';
  import Overview from '../../Overview.svelte';
  import Settings from '../../Settings.svelte';
  import Webhook from '../../Webhook.svelte';

  const { data } = $props();

  let app: AppDetails | undefined = $state();
  let pods: PodInfo[] = $state([]);
  let events: EventInfo[] = $state([]);
  let providers: ProviderInfo[] = $state([]);
  let principals: Principals | undefined = $state();
  let storageClasses: StorageClassInfo[] = $state([]);
  let pullSecrets: string[] = $state([]);
  let secrets: string[] | undefined = $state();
  let webhook: WebhookInfo | undefined = $state();
  let registry = $state('');
  let deleteOpen = $state(false);
  let redeploying = $state(false);

  $effect(() => {
    data.app.then((res) => {
      if (!res.data) {
        goto(
          res.response?.status === 404
            ? '/apps?error=not_found'
            : '/apps?error=other'
        );
        return;
      }
      app = res.data;
    });
  });
  $effect(() => {
    data.pods.then((d) => (pods = d));
  });
  $effect(() => {
    data.events.then((d) => (events = d));
  });
  $effect(() => {
    data.providers.then((d) => (providers = d));
  });
  $effect(() => {
    data.principals.then((d) => (principals = d));
    data.storageClasses.then((d) => (storageClasses = d));
    data.pullSecrets.then((d) => (pullSecrets = d));
  });
  $effect(() => {
    data.secrets.then((d) => (secrets = d));
  });
  $effect(() => {
    data.webhook.then((d) => (webhook = d));
  });
  $effect(() => {
    data.registry.then((h) => (registry = h));
  });

  let tab = $derived(page.params.tab ?? 'overview');
  let base = $derived(`/apps/${data.path.name}`);
  let nav = $derived(
    [
      ['Overview', ''],
      ['Settings', '/settings'],
      ['Logs', '/logs'],
      ['Deploys', '/deploys'],
      ['Images', '/images'],
      ['Webhook', '/webhook']
    ].map(([title, segment]) => ({
      // shortcut: SimpleSidebar marks only exact urls active, so Settings links to the open section
      href:
        segment === '/settings' && tab === 'settings'
          ? page.url.pathname
          : `${base}${segment}`,
      title
    }))
  );

  const redeploy = async () => {
    redeploying = true;
    const res = await redeployApp({ path: data.path });
    redeploying = false;
    if (res.error) {
      toast.error('Failed to request a redeploy');
    } else {
      toast.success('Redeploy requested, the image is pulled again.');
    }
  };
</script>

<div class="flex h-full min-h-0 w-full flex-col p-4">
  <div class="ml-7 flex flex-wrap items-center gap-2 md:m-0">
    <Button size="icon" variant="ghost" href="/apps">
      <ArrowLeft class="size-5" />
    </Button>
    <h3 class="flex items-center text-xl font-medium break-all">
      {data.path.name}
    </h3>
    <Button
      class="ml-auto cursor-pointer"
      variant="outline"
      onclick={redeploy}
      disabled={redeploying || !app}
    >
      <RefreshCw />
      Redeploy
    </Button>
    <Button
      class="cursor-pointer"
      variant="destructive"
      onclick={() => (deleteOpen = true)}
      disabled={!app}
    >
      <Trash />
      Delete
    </Button>
  </div>
  <Separator class="my-4" />
  {#if !app}
    <Skeleton class="h-64 w-full" />
  {:else}
    <div class="flex min-h-0 grow flex-col gap-4 lg:flex-row lg:gap-6">
      <!-- scrolls on narrow screens without showing a scrollbar -->
      <aside
        data-testid="app-nav"
        class="shrink-0 [scrollbar-width:none] overflow-x-auto lg:w-40 lg:overflow-visible"
      >
        <SimpleSidebar items={nav} class="" />
      </aside>
      <Separator orientation="horizontal" class="lg:hidden" />
      <Separator orientation="vertical" class="hidden lg:block" />
      <!-- the padding keeps the card borders inside the scroll box -->
      <div
        data-testid="app-tab"
        class={[
          '-m-1 flex min-h-0 min-w-0 flex-1 flex-col overflow-auto p-1',
          (tab === 'overview' || tab === 'logs') && 'lg:overflow-visible'
        ]}
      >
        {#if tab === 'overview'}
          <Overview {app} {pods} {events} />
        {:else if tab === 'settings'}
          <Settings
            {app}
            section={page.params.section ?? 'app'}
            {secrets}
            {providers}
            {principals}
            {pullSecrets}
            {registry}
            {storageClasses}
          />
        {:else if tab === 'logs'}
          <Logs path={data.path} {pods} />
        {:else if tab === 'deploys'}
          <Deploys history={app.status.history ?? []} />
        {:else if tab === 'images'}
          <Images
            name={data.path.name}
            apps={data.apps}
            images={data.images}
            registry={data.registry}
          />
        {:else}
          <Webhook path={data.path} {webhook} />
        {/if}
      </div>
    </div>
  {/if}
</div>
<DeleteApp
  app={data.path}
  bind:open={deleteOpen}
  ondeleted={() => {
    invalidate((url) => url.pathname.startsWith('/api/apps'));
    setTimeout(() => goto('/apps'));
  }}
/>
