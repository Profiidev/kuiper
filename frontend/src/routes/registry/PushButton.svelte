<script lang="ts">
  import Upload from '@lucide/svelte/icons/upload';
  import * as Dialog from '@profidev/pleiades/components/ui/dialog';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import PushHelp from './PushHelp.svelte';

  interface Props {
    host: string;
    /** The repository to push to, `<app>` for the generic commands. */
    name: string;
    /** Apps the user can pick in the commands. */
    names?: string[];
    description: string;
    class?: string;
  }

  const { host, name, names, description, class: className }: Props = $props();

  let open = $state(false);
</script>

<Button class={['cursor-pointer', className]} onclick={() => (open = true)}>
  <Upload />
  Push
</Button>
<Dialog.Root bind:open>
  <Dialog.Content class="sm:max-w-2xl">
    <Dialog.Header>
      <Dialog.Title>Push an image</Dialog.Title>
      <Dialog.Description>{description}</Dialog.Description>
    </Dialog.Header>
    <PushHelp {host} {name} {names} />
  </Dialog.Content>
</Dialog.Root>
