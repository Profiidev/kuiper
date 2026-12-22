<script lang="ts">
  import { goto, invalidate } from '$app/navigation';
  import { page } from '$app/state';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import Trash from '@lucide/svelte/icons/trash';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Separator } from '@profidev/pleiades/components/ui/separator';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';
  import * as Tabs from '@profidev/pleiades/components/ui/tabs';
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
  import DeleteApp from '../../DeleteApp.svelte';
  import { status } from '../../table.svelte';
  import Deploys from '../Deploys.svelte';
  import Logs from '../Logs.svelte';
  import Overview from '../Overview.svelte';
  import Secrets from '../Secrets.svelte';
  import Settings from '../Settings.svelte';
  import Webhook from '../Webhook.svelte';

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
  let deleteOpen = $state(false);
  let redeploying = $state(false);

  let ready = $derived(app?.status.conditions?.find((c) => c.type === 'Ready'));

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
    {#if app}
      <span class="text-muted-foreground text-sm" data-testid="app-status">
        {status({
          ready: ready?.status === 'True',
          reason: ready?.reason ?? ''
        })}
      </span>
    {/if}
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
    <Tabs.Root
      value={page.params.tab ?? 'overview'}
      class="min-h-0 grow"
      onValueChange={(tab) => {
        const segment = tab === 'overview' ? '' : `/${tab}`;
        goto(`/apps/${data.path.name}${segment}`, {
          reset: false
        });
      }}
    >
      <!-- scrolls on narrow screens without showing a scrollbar -->
      <Tabs.List
        class="max-w-full [scrollbar-width:none] justify-start overflow-x-auto overflow-y-hidden"
      >
        <Tabs.Trigger value="overview">Overview</Tabs.Trigger>
        <Tabs.Trigger value="settings">Settings</Tabs.Trigger>
        <Tabs.Trigger value="secrets">Secrets</Tabs.Trigger>
        <Tabs.Trigger value="logs">Logs</Tabs.Trigger>
        <Tabs.Trigger value="deploys">Deploys</Tabs.Trigger>
        <Tabs.Trigger value="webhook">Webhook</Tabs.Trigger>
      </Tabs.List>
      <Tabs.Content value="overview" class="-m-1 overflow-auto p-1">
        <Overview {app} {pods} {events} />
      </Tabs.Content>
      <!-- the padding keeps the card borders inside the scroll box -->
      <Tabs.Content value="settings" class="-m-1 overflow-auto p-1">
        <Settings
          {app}
          {providers}
          {principals}
          {pullSecrets}
          {storageClasses}
        />
      </Tabs.Content>
      <Tabs.Content value="secrets">
        {#if secrets}
          <Secrets path={data.path} keys={secrets} />
        {/if}
      </Tabs.Content>
      <Tabs.Content value="logs">
        <Logs path={data.path} {pods} />
      </Tabs.Content>
      <Tabs.Content value="deploys" class="-m-1 overflow-auto p-1">
        <Deploys history={app.status.history ?? []} />
      </Tabs.Content>
      <Tabs.Content value="webhook">
        <Webhook path={data.path} {webhook} />
      </Tabs.Content>
    </Tabs.Root>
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
