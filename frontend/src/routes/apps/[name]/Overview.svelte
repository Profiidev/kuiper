<script lang="ts">
  import { Badge } from '@profidev/pleiades/components/ui/badge';
  import * as Card from '@profidev/pleiades/components/ui/card';
  import * as Table from '@profidev/pleiades/components/ui/table';
  import type { AppDetails, EventInfo, PodInfo } from '#lib/client/index.ts';

  interface Props {
    app: AppDetails;
    pods: PodInfo[];
    events: EventInfo[];
  }

  const { app, pods, events }: Props = $props();
</script>

<div class="grid gap-4 lg:grid-cols-2">
  <Card.Root>
    <Card.Header>
      <Card.Title>Deployment</Card.Title>
    </Card.Header>
    <Card.Content class="space-y-2 text-sm">
      <p class="break-all">
        Image: <span class="font-mono">{app.spec.image}</span>
      </p>
      <p class="break-all">
        Digest: <span class="font-mono">{app.status.digest ?? '-'}</span>
      </p>
      <div>
        URLs:
        {#each app.status.urls ?? [] as url (url)}
          <a class="ml-1 underline" href={url} target="_blank" rel="noreferrer">
            {url}
          </a>
        {:else}
          -
        {/each}
      </div>
    </Card.Content>
  </Card.Root>
  <Card.Root>
    <Card.Header>
      <Card.Title>Status</Card.Title>
    </Card.Header>
    <Card.Content class="space-y-2 text-sm">
      {#each app.status.conditions ?? [] as condition (condition.type)}
        <div class="flex items-center gap-2" data-testid="condition">
          <Badge
            variant={condition.status === 'True' ? 'default' : 'destructive'}
          >
            {condition.type}
          </Badge>
          <span>{condition.reason}</span>
          <span class="text-muted-foreground truncate">
            {condition.message}
          </span>
        </div>
      {:else}
        <p class="text-muted-foreground">Not reconciled yet</p>
      {/each}
    </Card.Content>
  </Card.Root>
  <Card.Root>
    <Card.Header>
      <Card.Title>Pods</Card.Title>
    </Card.Header>
    <Card.Content>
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
          {#each pods as pod (pod.name)}
            <Table.Row>
              <Table.Cell class="font-mono">{pod.name}</Table.Cell>
              <Table.Cell>{pod.phase}</Table.Cell>
              <Table.Cell>{pod.ready ? 'Yes' : 'No'}</Table.Cell>
              <Table.Cell>{pod.restarts}</Table.Cell>
            </Table.Row>
          {:else}
            <Table.Row>
              <Table.Cell colspan={4} class="text-muted-foreground">
                No pods
              </Table.Cell>
            </Table.Row>
          {/each}
        </Table.Body>
      </Table.Root>
    </Card.Content>
  </Card.Root>
  <Card.Root>
    <Card.Header>
      <Card.Title>Events</Card.Title>
    </Card.Header>
    <Card.Content class="space-y-2 text-sm">
      {#each events as event, i (i)}
        <div>
          <Badge
            variant={event.type === 'Warning' ? 'destructive' : 'secondary'}
          >
            {event.reason}
          </Badge>
          <span class="text-muted-foreground">{event.object}</span>
          {#if event.count > 1}<span>(x{event.count})</span>{/if}
          <p>{event.message}</p>
        </div>
      {:else}
        <p class="text-muted-foreground">No events</p>
      {/each}
    </Card.Content>
  </Card.Root>
</div>
