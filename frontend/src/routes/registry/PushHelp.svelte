<script lang="ts">
  import { CopyButton } from '@profidev/pleiades/components/ui-extra/copy-button';
  import { Input } from '@profidev/pleiades/components/ui/input';
  import { pushCommands } from './format';

  const { host, name }: { host: string; name: string } = $props();
</script>

<div class="grid gap-2">
  {#each pushCommands(host, name) as command (command)}
    <div class="flex min-w-0 gap-2">
      <Input readonly value={command} class="font-mono" aria-label="Command" />
      <CopyButton text={command} />
    </div>
  {/each}
</div>
