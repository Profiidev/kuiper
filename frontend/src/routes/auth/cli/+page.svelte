<script lang="ts">
  import * as Card from '@profidev/pleiades/components/ui/card';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Spinner } from '@profidev/pleiades/components/ui/spinner';
  import { Snippet } from '@profidev/pleiades/components/ui-extra/snippet';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import { onMount } from 'svelte';
  import { newCliCode } from '#lib/client/index.ts';
  import { sendCliCode } from '#lib/backend/cli.ts';

  type Status = 'requesting' | 'sending' | 'error' | 'manual' | 'finished';

  let status: Status = $state('requesting');
  let code = $state('');

  const login = async () => {
    status = 'requesting';
    const res = await newCliCode();
    if (!res.data) {
      status = 'error';
      return;
    }
    ({ code } = res.data);
    status = 'sending';
    if (await sendCliCode(code)) {
      status = 'finished';
      // Browsers only close windows a script opened, the message stays for the others
      window.close();
    } else {
      status = 'manual';
    }
  };

  onMount(login);
</script>

<div class="grid h-full place-items-center p-4">
  <Card.Root class="w-full max-w-sm">
    <Card.Header>
      <Card.Title>CLI Login</Card.Title>
      <Card.Description>Log in the kuiper CLI on this machine</Card.Description>
    </Card.Header>
    <Card.Content class="flex flex-col gap-2">
      {#if status === 'requesting' || status === 'sending'}
        <p class="flex items-center gap-2">
          <Spinner />
          {status === 'requesting'
            ? 'Requesting a login code...'
            : 'Sending the code to the CLI...'}
        </p>
      {:else if status === 'error'}
        <p class="text-destructive">Failed to get a login code.</p>
        <Button variant="outline" onclick={login}>
          <RotateCcw />
          Try again
        </Button>
      {:else if status === 'manual'}
        <p>The CLI did not answer. Paste this code into it:</p>
        <Snippet text={code} />
      {:else}
        <p>The CLI is logged in. You can close this window.</p>
      {/if}
    </Card.Content>
  </Card.Root>
</div>
