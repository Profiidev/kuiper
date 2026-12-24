<script lang="ts">
  import ExternalLink from '@lucide/svelte/icons/external-link';
  import Plus from '@lucide/svelte/icons/plus';
  import * as Card from '@profidev/pleiades/components/ui/card';
  import { Badge } from '@profidev/pleiades/components/ui/badge';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { ScrollArea } from '@profidev/pleiades/components/ui/scroll-area';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';
  import type {
    AppInfo,
    RecentDeploy,
    RepositoryInfo,
    TokenInfo,
    UserInfo
  } from '#lib/client/index.ts';
  import { Permission } from '#lib/permissions.svelte.ts';
  import { ago } from './apps/spec';
  import { status } from './apps/table.svelte';
  import PushButton from './registry/PushButton.svelte';
  import { repositoryRows } from './registry/images/table.svelte';
  import {
    PLACEHOLDER,
    formatSize,
    shortDigest,
    totalSize
  } from './registry/format';
  import {
    DISABLED,
    activeTokens,
    byHealth,
    byPush,
    expiresSoon,
    removedSoon,
    shortImage
  } from './overview';

  const { data } = $props();

  type List<T> = T[] | typeof DISABLED | null | undefined;

  // `undefined` while loading, `null` when the API call failed
  let user: UserInfo | undefined = $state();
  let apps: List<AppInfo> = $state();
  let deploys: List<RecentDeploy> = $state();
  let repos: List<RepositoryInfo> = $state();
  let tokens: TokenInfo[] | null | undefined = $state();
  let host: string | undefined = $state();

  $effect(() => {
    data.user.then((u) => (user = u));
  });
  $effect(() => {
    data.apps.then((a) => (apps = a));
  });
  $effect(() => {
    data.deploys.then((d) => (deploys = d));
  });
  $effect(() => {
    data.images.then((i) => (repos = i));
  });
  $effect(() => {
    // oxlint-disable-next-line unicorn/no-null
    data.tokens.then((t) => (tokens = t ?? null));
  });
  $effect(() => {
    data.registry.then((h) => (host = h));
  });

  const isList = <T>(list: List<T>): list is T[] => Array.isArray(list);

  let canCreate = $derived(
    user?.permissions.includes(Permission.APP_CREATE) ||
      user?.permissions.includes(Permission.APP_ADMIN) ||
      false
  );
  let sortedApps = $derived(isList(apps) ? byHealth(apps) : []);
  let readyCount = $derived(sortedApps.filter((a) => a.ready).length);
  let images = $derived(isList(repos) ? repos.flatMap((r) => r.images) : []);
  let active = $derived(tokens ? activeTokens(tokens) : []);
  let soonCount = $derived(active.filter((t) => expiresSoon(t)).length);
  let registryOff = $derived(host === '');

  const today = new Date().toLocaleDateString(undefined, {
    dateStyle: 'full'
  });
</script>

{#snippet listState(list: unknown, what: string, off: string)}
  {#if list === undefined}
    <div class="flex flex-col gap-2">
      {#each [0, 1, 2] as index (index)}
        <Skeleton class="h-8 w-full" />
      {/each}
    </div>
  {:else if list === DISABLED}
    <p class="text-muted-foreground text-sm">{off}</p>
  {:else}
    <p class="text-destructive text-sm">Failed to load {what}.</p>
  {/if}
{/snippet}

{#snippet stat(label: string, value: string, detail: string, tone = '')}
  <Card.Root class="gap-1 py-4">
    <Card.Header class="px-4">
      <Card.Description>{label}</Card.Description>
      <Card.Title class={['text-2xl', tone]}>{value}</Card.Title>
    </Card.Header>
    <Card.Content class="text-muted-foreground px-4 text-sm">
      {detail}
    </Card.Content>
  </Card.Root>
{/snippet}

<div class="flex h-full flex-col p-4">
  <div class="ml-7 md:m-0">
    {#if user}
      <h3 class="text-xl font-medium">Welcome back, {user.name}</h3>
    {:else}
      <Skeleton class="h-7 w-64" />
    {/if}
    <p class="text-muted-foreground text-sm">Overview · {today}</p>
  </div>

  <ScrollArea class="mt-4 min-h-0 grow">
    <div class="flex flex-col gap-4 p-px">
      <div class="grid grid-cols-2 gap-4 lg:grid-cols-4">
        {@render stat(
          'Apps ready',
          isList(apps) ? `${readyCount} / ${sortedApps.length}` : '-',
          apps === DISABLED
            ? 'Kubernetes is disabled'
            : `${sortedApps.length - readyCount} need attention`,
          isList(apps) && readyCount < sortedApps.length ? 'text-red-500' : ''
        )}
        {@render stat(
          'Registry storage',
          isList(repos) ? formatSize(totalSize(images)) : '-',
          isList(repos)
            ? `${repos.length} repositories`
            : registryOff
              ? 'Registry is disabled'
              : '',
          ''
        )}
        {@render stat(
          'Images removed soon',
          isList(repos) ? `${removedSoon(repos)}` : '-',
          'Not kept by the cleanup',
          ''
        )}
        {@render stat(
          'Active tokens',
          tokens ? `${active.length}` : '-',
          soonCount ? `${soonCount} expire within 7 days` : 'Registry access',
          soonCount ? 'text-yellow-500' : ''
        )}
      </div>

      <div class="grid grid-cols-1 gap-4 lg:grid-cols-2">
        <Card.Root>
          <Card.Header>
            <Card.Title>Apps</Card.Title>
            <Card.Description>Not ready first</Card.Description>
            <Card.Action class="flex items-center gap-2">
              <Button size="sm" variant="link" class="px-0" href="/apps">
                View all
              </Button>
              {#if canCreate}
                <Button size="sm" variant="outline" href="/apps/create">
                  <Plus />
                  New
                </Button>
              {/if}
            </Card.Action>
          </Card.Header>
          <Card.Content>
            {#if !isList(apps)}
              {@render listState(apps, 'apps', 'Kubernetes is disabled.')}
            {:else}
              <ul class="flex flex-col gap-1">
                {#each sortedApps as app (app.uid)}
                  <li
                    class="hover:bg-muted/50 flex items-center gap-2 rounded-md p-2"
                  >
                    <span
                      class={[
                        'size-2 shrink-0 rounded-full',
                        app.ready ? 'bg-green-500' : 'bg-red-500'
                      ]}
                      aria-hidden="true"
                    ></span>
                    <a
                      class="min-w-0 truncate font-medium hover:underline"
                      href="/apps/{app.name}"
                    >
                      {app.name}
                    </a>
                    {#if !app.ready}
                      <Badge variant="destructive">{status(app)}</Badge>
                    {/if}
                    <span class="ml-auto flex shrink-0 items-center gap-1">
                      {#each app.urls as url (url)}
                        <a
                          href={url}
                          target="_blank"
                          rel="noopener noreferrer"
                          class="text-muted-foreground hover:text-foreground"
                          title={url}
                          aria-label="Open {url}"
                        >
                          <ExternalLink class="size-4" />
                        </a>
                      {/each}
                    </span>
                  </li>
                {:else}
                  <li class="text-muted-foreground p-2 text-sm">
                    No apps yet.
                  </li>
                {/each}
              </ul>
            {/if}
          </Card.Content>
        </Card.Root>

        <Card.Root>
          <Card.Header>
            <Card.Title>Recent deploys</Card.Title>
          </Card.Header>
          <Card.Content>
            {#if !isList(deploys)}
              {@render listState(deploys, 'deploys', 'Kubernetes is disabled.')}
            {:else}
              <ul class="flex flex-col gap-1">
                {#each deploys as deploy (`${deploy.app}-${deploy.at}`)}
                  <li class="flex min-w-0 items-center gap-2 p-2">
                    <a
                      class="shrink-0 font-medium hover:underline"
                      href="/apps/{deploy.app}"
                    >
                      {deploy.app}
                    </a>
                    <Badge variant="secondary">{deploy.reason}</Badge>
                    <span
                      class="text-muted-foreground min-w-0 truncate font-mono text-xs"
                      title={deploy.digest ?? deploy.image}
                    >
                      {shortImage(deploy.image)}{deploy.digest
                        ? ` @${shortDigest(deploy.digest)}`
                        : ''}
                    </span>
                    <span
                      class="text-muted-foreground ml-auto shrink-0 text-xs"
                      title={new Date(deploy.at).toLocaleString()}
                    >
                      {ago(deploy.at)}
                    </span>
                  </li>
                {:else}
                  <li class="text-muted-foreground p-2 text-sm">
                    No deploys yet.
                  </li>
                {/each}
              </ul>
            {/if}
          </Card.Content>
        </Card.Root>

        <Card.Root>
          <Card.Header>
            <Card.Title>Access tokens</Card.Title>
            <Card.Description>Expiring first</Card.Description>
            <Card.Action>
              <Button
                size="sm"
                variant="link"
                class="px-0"
                href="/registry/tokens"
              >
                Manage
              </Button>
            </Card.Action>
          </Card.Header>
          <Card.Content>
            {#if registryOff}
              <p class="text-muted-foreground text-sm">Registry is disabled.</p>
            {:else if !tokens}
              {@render listState(tokens, 'tokens', '')}
            {:else}
              <ul class="flex flex-col gap-1">
                {#each active as token (token.id)}
                  <li class="flex items-center gap-2 p-2">
                    <span class="truncate font-medium">{token.name}</span>
                    <span
                      class={[
                        'ml-auto shrink-0 text-right text-xs',
                        expiresSoon(token)
                          ? 'text-yellow-500'
                          : 'text-muted-foreground'
                      ]}
                    >
                      {token.expires_at
                        ? `Expires ${new Date(token.expires_at).toLocaleDateString()}`
                        : 'Never expires'} · {token.last_used_at
                        ? `used ${ago(token.last_used_at)}`
                        : 'never used'}
                    </span>
                  </li>
                {:else}
                  <li class="text-muted-foreground p-2 text-sm">
                    No active tokens.
                  </li>
                {/each}
              </ul>
            {/if}
          </Card.Content>
        </Card.Root>

        <Card.Root>
          <Card.Header>
            <Card.Title>Images</Card.Title>
            <Card.Description>Last pushed first</Card.Description>
            <Card.Action class="flex items-center gap-2">
              <Button
                size="sm"
                variant="link"
                class="px-0"
                href="/registry/images"
              >
                View all
              </Button>
              {#if host}
                <PushButton
                  {host}
                  name={PLACEHOLDER}
                  names={sortedApps.map((a) => a.name)}
                  class="h-8"
                  description="Log in with an access token as the password, then push to the name of your app."
                />
              {/if}
            </Card.Action>
          </Card.Header>
          <Card.Content>
            {#if !isList(repos)}
              {@render listState(repos, 'images', 'Registry is disabled.')}
            {:else}
              <ul class="flex flex-col gap-1">
                {#each byPush(repositoryRows(repos)) as repo (repo.name)}
                  <li class="flex min-w-0 items-center gap-2 p-2">
                    <a
                      class="min-w-0 truncate font-medium hover:underline"
                      href={repo.reservation
                        ? '/registry/images'
                        : `/apps/${repo.name}/images`}
                    >
                      {repo.name}
                    </a>
                    <Badge variant="secondary">{repo.status}</Badge>
                    <span
                      class="text-muted-foreground ml-auto shrink-0 text-xs"
                      title={repo.pushed?.toLocaleString()}
                    >
                      {repo.count} images · {formatSize(repo.size)}{repo.pushed
                        ? ` · ${ago(repo.pushed)}`
                        : ''}
                    </span>
                  </li>
                {:else}
                  <li class="text-muted-foreground p-2 text-sm">
                    No images yet.
                  </li>
                {/each}
              </ul>
            {/if}
          </Card.Content>
        </Card.Root>
      </div>
    </div>
  </ScrollArea>
</div>
