<script lang="ts">
  import { CopyButton } from '@profidev/pleiades/components/ui-extra/copy-button';
  import { Input } from '@profidev/pleiades/components/ui/input';
  import { Textarea } from '@profidev/pleiades/components/ui/textarea';
  import type { Webhook } from '#lib/client/index.ts';
  import InfoTip from '../fields/InfoTip.svelte';
  import { curl, workflow } from './webhook';

  interface Props {
    path: { name: string };
    webhook?: Webhook;
  }

  const { path, webhook }: Props = $props();

  let steps = $derived(webhook ? workflow(webhook, path.name) : '');
  let command = $derived(webhook ? curl(webhook) : '');
</script>

{#if webhook}
  <div class="grid max-w-3xl gap-3">
    <div class="flex items-center gap-2">
      <label class="text-sm" for="webhook-url">URL</label>
      <InfoTip
        label="the webhook"
        text={'A POST to the webhook pulls the image tag again and redeploys the app if the image changed, e.g. as the last step of a CI pipeline. It logs in with an access token that may redeploy this app. A JSON body { "tag": "v2" } deploys that tag of the app\'s registry image.'}
      />
    </div>
    <div class="flex min-w-0 gap-2">
      <Input id="webhook-url" readonly value={webhook.url} class="font-mono" />
      <CopyButton text={webhook.url} />
    </div>
    <label class="text-sm" for="webhook-workflow">
      GitHub Actions steps, with an
      <a class="underline" href="/registry/tokens">access token</a> in the
      secret <code>KUIPER_TOKEN</code>
    </label>
    <div class="flex min-w-0 items-start gap-2">
      <Textarea
        id="webhook-workflow"
        readonly
        value={steps}
        rows={steps.split('\n').length}
        class="font-mono"
      />
      <CopyButton text={steps} />
    </div>
    <label class="text-sm" for="webhook-curl">Example</label>
    <div class="flex min-w-0 gap-2">
      <Input id="webhook-curl" readonly value={command} class="font-mono" />
      <CopyButton text={command} />
    </div>
  </div>
{:else}
  <p>The webhook is not available.</p>
{/if}
