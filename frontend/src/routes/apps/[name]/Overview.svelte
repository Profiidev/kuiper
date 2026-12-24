<script lang="ts">
  import CircleAlert from '@lucide/svelte/icons/circle-alert';
  import CircleCheck from '@lucide/svelte/icons/circle-check';
  import Info from '@lucide/svelte/icons/info';
  import TriangleAlert from '@lucide/svelte/icons/triangle-alert';
  import { Badge } from '@profidev/pleiades/components/ui/badge';
  import * as Card from '@profidev/pleiades/components/ui/card';
  import { ScrollArea } from '@profidev/pleiades/components/ui/scroll-area';
  import * as Table from '@profidev/pleiades/components/ui/table';
  import type { AppDetails, EventInfo, PodInfo } from '#lib/client/index.ts';
  import { ago } from '../spec';

  interface Props {
    /** Undefined while loading, like the lists. */
    app?: AppDetails;
    pods?: PodInfo[];
    events?: EventInfo[];
  }

  const { app, pods, events }: Props = $props();
</script>

<!-- wide screens: deployment and status as high as needed (capped), pods and events take
     the rest; every card scrolls its own content -->
<div
  class="grid gap-4 lg:h-full lg:grid-cols-2 lg:grid-rows-[auto_minmax(0,1fr)]"
>
  <Card.Root class="min-h-0 lg:max-h-72">
    <Card.Header>
      <Card.Title>Deployment</Card.Title>
    </Card.Header>
    <Card.Content class="min-h-0 flex-1">
      <ScrollArea class="h-full">
        <div class="space-y-2 text-sm">
          <p class="break-all">
            Image: <span class="font-mono">{app?.spec.image ?? '-'}</span>
          </p>
          <p class="break-all">
            Digest: <span class="font-mono">{app?.status.digest ?? '-'}</span>
          </p>
          <div>
            URLs:
            {#each app?.status.urls ?? [] as url (url)}
              <a
                class="ml-1 underline"
                href={url}
                target="_blank"
                rel="noreferrer"
              >
                {url}
              </a>
            {:else}
              -
            {/each}
          </div>
        </div>
      </ScrollArea>
    </Card.Content>
  </Card.Root>
  <Card.Root class="min-h-0 lg:max-h-72">
    <Card.Header>
      <Card.Title>Status</Card.Title>
    </Card.Header>
    <Card.Content class="min-h-0 flex-1">
      <ScrollArea class="h-full">
        <div>
          <ul class="divide-y text-sm">
            {#each app?.status.conditions ?? [] as condition (condition.type)}
              {@const ok = condition.status === 'True'}
              <li
                class="flex gap-3 py-2.5 first:pt-0 last:pb-0"
                data-testid="condition"
              >
                {#if ok}
                  <CircleCheck class="mt-0.5 size-4 shrink-0 text-green-500" />
                {:else}
                  <CircleAlert
                    class="text-destructive mt-0.5 size-4 shrink-0"
                  />
                {/if}
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-baseline gap-x-2">
                    <span class="font-medium">{condition.type}</span>
                    <span class="text-muted-foreground">
                      {condition.reason}
                    </span>
                    <span class="text-muted-foreground ml-auto text-xs">
                      {ago(condition.lastTransitionTime)}
                    </span>
                  </div>
                  {#if condition.message}
                    <p class="text-muted-foreground mt-0.5 break-words">
                      {condition.message}
                    </p>
                  {/if}
                </div>
              </li>
            {:else}
              <li class="text-muted-foreground">
                {app ? 'Not reconciled yet' : 'Loading...'}
              </li>
            {/each}
          </ul>
        </div>
      </ScrollArea>
    </Card.Content>
  </Card.Root>
  <Card.Root class="min-h-0">
    <Card.Header>
      <Card.Title>Pods</Card.Title>
    </Card.Header>
    <Card.Content class="min-h-0 flex-1">
      <ScrollArea class="h-full">
        <div>
          <Table.Root>
            <Table.Header>
              <Table.Row>
                <Table.Head>Name</Table.Head>
                <Table.Head>Phase</Table.Head>
                <Table.Head>Ready</Table.Head>
                <Table.Head>Restarts</Table.Head>
              </Table.Row>
            </Table.Header>
            <Table.Body>
              {#each pods ?? [] as pod (pod.name)}
                <Table.Row>
                  <Table.Cell class="font-mono">{pod.name}</Table.Cell>
                  <Table.Cell>{pod.phase}</Table.Cell>
                  <Table.Cell>{pod.ready ? 'Yes' : 'No'}</Table.Cell>
                  <Table.Cell>{pod.restarts}</Table.Cell>
                </Table.Row>
              {:else}
                <Table.Row>
                  <Table.Cell colspan={4} class="text-muted-foreground">
                    {pods ? 'No pods' : 'Loading...'}
                  </Table.Cell>
                </Table.Row>
              {/each}
            </Table.Body>
          </Table.Root>
        </div>
      </ScrollArea>
    </Card.Content>
  </Card.Root>
  <Card.Root class="min-h-0">
    <Card.Header>
      <Card.Title>Events</Card.Title>
    </Card.Header>
    <Card.Content class="min-h-0 flex-1">
      <ScrollArea class="h-full">
        <div>
          <ul class="divide-y text-sm">
            {#each events ?? [] as event, i (i)}
              {@const warning = event.type === 'Warning'}
              <li
                class="flex gap-3 py-2.5 first:pt-0 last:pb-0"
                data-testid="event"
              >
                {#if warning}
                  <TriangleAlert
                    class="mt-0.5 size-4 shrink-0 text-amber-500"
                  />
                {:else}
                  <Info class="text-muted-foreground mt-0.5 size-4 shrink-0" />
                {/if}
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-baseline gap-x-2">
                    <span class="font-medium">{event.reason}</span>
                    <span
                      class="text-muted-foreground font-mono text-xs break-all"
                    >
                      {event.object}
                    </span>
                    {#if event.count > 1}
                      <Badge variant="secondary">{event.count}x</Badge>
                    {/if}
                    {#if event.last}
                      <span class="text-muted-foreground ml-auto text-xs">
                        {ago(event.last)}
                      </span>
                    {/if}
                  </div>
                  <p class="mt-0.5 break-words">{event.message}</p>
                </div>
              </li>
            {:else}
              <li class="text-muted-foreground">
                {events ? 'No events' : 'Loading...'}
              </li>
            {/each}
          </ul>
        </div>
      </ScrollArea>
    </Card.Content>
  </Card.Root>
</div>
