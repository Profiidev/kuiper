<script lang="ts">
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import { CopyButton } from '@profidev/pleiades/components/ui-extra/copy-button';
  import { Input } from '@profidev/pleiades/components/ui/input';
  import { toast } from '@profidev/pleiades/components/util/general';
  import { invalidate } from '$app/navigation';
  import z from 'zod';
  import { type Webhook, regenerateAppWebhook } from '#lib/client/index.ts';

  interface Props {
    path: { namespace: string; name: string };
    webhook?: Webhook;
  }

  const { path, webhook }: Props = $props();

  let curl = $derived(
    webhook
      ? `curl -X POST -H "Authorization: Bearer ${webhook.token}" ${webhook.url}`
      : ''
  );

  const regenerate = async () => {
    const res = await regenerateAppWebhook({ path });
    if (res.error) return { error: 'Failed to regenerate the token' };
    toast.success('New token generated, the old one no longer works.');
    await invalidate(`/api/apps/${path.namespace}/${path.name}/webhook`);
  };
</script>

<p class="text-muted-foreground mb-4 text-sm">
  A POST to the webhook pulls the image tag again and redeploys the app if the
  image changed, e.g. as the last step of a CI pipeline.
</p>
{#if webhook}
  <div class="grid max-w-3xl gap-3">
    <label class="text-sm" for="webhook-url">URL</label>
    <div class="flex min-w-0 gap-2">
      <Input id="webhook-url" readonly value={webhook.url} class="font-mono" />
      <CopyButton text={webhook.url} />
    </div>
    <label class="text-sm" for="webhook-token">Token</label>
    <div class="flex min-w-0 gap-2">
      <Input
        id="webhook-token"
        readonly
        type="password"
        value={webhook.token}
        class="font-mono"
      />
      <CopyButton text={webhook.token} />
    </div>
    <label class="text-sm" for="webhook-curl">Example</label>
    <div class="flex min-w-0 gap-2">
      <Input id="webhook-curl" readonly value={curl} class="font-mono" />
      <CopyButton text={curl} />
    </div>
    <div>
      <FormDialog
        title="Regenerate Token"
        description="The current token stops working immediately."
        confirm="Regenerate"
        confirmVariant="destructive"
        trigger={{ text: 'Regenerate token', variant: 'outline' }}
        triggerInner={undefined}
        onsubmit={regenerate}
        schema={z.object({})}
        confirmIcon={RotateCcw}
      />
    </div>
  </div>
{:else}
  <p>The webhook token is not created yet.</p>
{/if}
