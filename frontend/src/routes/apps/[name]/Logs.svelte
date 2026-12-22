<script lang="ts">
  import * as Select from '@profidev/pleiades/components/ui/select';
  import type { PodInfo } from '#lib/client/index.ts';

  interface Props {
    path: { name: string };
    pods: PodInfo[];
  }

  const { path, pods }: Props = $props();

  let pod = $state('');
  // The run before the last restart, its log tells why it crashed
  let run = $state('current');
  let lines: string[] = $state([]);
  let view: HTMLPreElement | undefined = $state();

  const MAX_LINES = 2000;

  $effect(() => {
    const params = new URLSearchParams();
    if (pod) params.set('pod', pod);
    if (run === 'previous') params.set('previous', 'true');
    const query = params.size ? `?${params}` : '';
    lines = [];
    let active = true;
    const socket = new WebSocket(`/api/apps/${path.name}/logs${query}`);
    socket.onmessage = (msg) => {
      lines = [...lines.slice(-MAX_LINES + 1), String(msg.data)];
    };
    socket.onclose = () => {
      if (active) lines = [...lines, '--- log stream closed ---'];
    };
    return () => {
      active = false;
      socket.close();
    };
  });

  $effect(() => {
    if (lines.length && view) view.scrollTop = view.scrollHeight;
  });
</script>

<div class="mb-2 flex flex-wrap gap-2">
  <Select.Root type="single" bind:value={pod}>
    <Select.Trigger class="w-80">{pod || 'Newest pod'}</Select.Trigger>
    <Select.Content>
      <Select.Item value="">Newest pod</Select.Item>
      {#each pods as p (p.name)}
        <Select.Item value={p.name}>{p.name}</Select.Item>
      {/each}
    </Select.Content>
  </Select.Root>
  <Select.Root type="single" bind:value={run}>
    <Select.Trigger class="w-48" aria-label="Run">
      {run === 'previous' ? 'Previous run' : 'Current run'}
    </Select.Trigger>
    <Select.Content>
      <Select.Item value="current">Current run</Select.Item>
      <Select.Item value="previous">Previous run</Select.Item>
    </Select.Content>
  </Select.Root>
</div>
<pre
  bind:this={view}
  class="bg-background min-h-80 flex-1 overflow-auto rounded-md border p-2 font-mono text-xs"
  data-testid="logs">{lines.join('\n')}</pre>
