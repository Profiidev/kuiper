<script lang="ts">
  import * as Select from '@profidev/pleiades/components/ui/select';
  import type { PodInfo } from '#lib/client/index.ts';

  interface Props {
    path: { namespace: string; name: string };
    pods: PodInfo[];
  }

  const { path, pods }: Props = $props();

  let pod = $state('');
  let lines: string[] = $state([]);
  let view: HTMLPreElement | undefined = $state();

  const MAX_LINES = 2000;

  $effect(() => {
    const query = pod ? `?pod=${encodeURIComponent(pod)}` : '';
    lines = [];
    let active = true;
    const socket = new WebSocket(
      `/api/apps/${path.namespace}/${path.name}/logs${query}`
    );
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

<Select.Root type="single" bind:value={pod}>
  <Select.Trigger class="mb-2 w-80">{pod || 'Newest pod'}</Select.Trigger>
  <Select.Content>
    <Select.Item value="">Newest pod</Select.Item>
    {#each pods as p (p.name)}
      <Select.Item value={p.name}>{p.name}</Select.Item>
    {/each}
  </Select.Content>
</Select.Root>
<pre
  bind:this={view}
  class="bg-muted h-[60vh] overflow-auto rounded-md p-2 font-mono text-xs"
  data-testid="logs">{lines.join('\n')}</pre>
