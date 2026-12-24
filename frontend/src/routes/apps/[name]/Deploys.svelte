<script lang="ts">
  import * as Table from '@profidev/pleiades/components/ui/table';
  import type { Deploy } from '#lib/client/index.ts';

  // Undefined while loading
  const { history }: { history?: Deploy[] } = $props();
</script>

<Table.Root>
  <Table.Header>
    <Table.Row>
      <Table.Head>Time</Table.Head>
      <Table.Head>Reason</Table.Head>
      <Table.Head>Image</Table.Head>
      <Table.Head>Digest</Table.Head>
    </Table.Row>
  </Table.Header>
  <Table.Body>
    {#each history ?? [] as deploy, i (i)}
      <Table.Row>
        <Table.Cell>{new Date(deploy.at).toLocaleString()}</Table.Cell>
        <Table.Cell>{deploy.reason}</Table.Cell>
        <Table.Cell class="font-mono">{deploy.image}</Table.Cell>
        <Table.Cell class="font-mono">
          {deploy.digest?.slice(0, 19) ?? '-'}
        </Table.Cell>
      </Table.Row>
    {:else}
      <Table.Row>
        <Table.Cell colspan={4} class="text-muted-foreground">
          {history ? 'No deploys yet' : 'Loading...'}
        </Table.Cell>
      </Table.Row>
    {/each}
  </Table.Body>
</Table.Root>
