<script lang="ts">
  import { CopyButton } from '@profidev/pleiades/components/ui-extra/copy-button';
  import { Input } from '@profidev/pleiades/components/ui/input';
  import * as Select from '@profidev/pleiades/components/ui/select';
  import { PLACEHOLDER, pushCommands } from './format';

  interface Props {
    host: string;
    /** The repository selected first, `<app>` for the generic commands. */
    name: string;
    /** Apps the user can pick to fill in the commands. */
    names?: string[];
  }

  const { host, name, names = [] }: Props = $props();

  let selected = $derived(name);
  let options = $derived([
    PLACEHOLDER,
    ...names.filter((n) => n !== PLACEHOLDER)
  ]);
</script>

<div class="grid gap-2">
  {#if names.length}
    <!-- Padding matches the command rows: their copy buttons are taller than the inputs -->
    <div class="py-0.5">
      <Select.Root type="single" bind:value={selected}>
        <Select.Trigger class="w-full" aria-label="App">
          {selected === PLACEHOLDER ? 'Any app' : selected}
        </Select.Trigger>
        <Select.Content>
          {#each options as option (option)}
            <Select.Item value={option}>
              {option === PLACEHOLDER ? 'Any app' : option}
            </Select.Item>
          {/each}
        </Select.Content>
      </Select.Root>
    </div>
  {/if}
  {#each pushCommands(host, selected) as command (command)}
    <div class="flex min-w-0 items-center gap-2">
      <Input readonly value={command} class="font-mono" aria-label="Command" />
      <CopyButton text={command} />
    </div>
  {/each}
</div>
