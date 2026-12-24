<script lang="ts">
  import { Snippet } from '@profidev/pleiades/components/ui-extra/snippet';
  import type { Webhook } from '#lib/client/index.ts';
  import InfoTip from '../fields/InfoTip.svelte';
  import { curl, workflow } from './webhook';

  interface Props {
    path: { name: string };
    /** Undefined while loading, null if it is not available. */
    webhook?: Webhook | null;
  }

  const { path, webhook }: Props = $props();

  let steps = $derived(webhook ? workflow(webhook, path.name) : 'Loading...');
  let command = $derived(webhook ? curl(webhook) : 'Loading...');
</script>

{#if webhook !== null}
  <div class="grid max-w-3xl gap-3">
    <div class="flex items-center gap-2">
      <span class="text-sm" id="webhook-url">URL</span>
      <InfoTip
        label="the webhook"
        text={'A POST to the webhook pulls the image tag again and redeploys the app if the image changed, e.g. as the last step of a CI pipeline. It logs in with an access token that may redeploy this app. A JSON body { "tag": "v2" } deploys that tag of the app\'s registry image.'}
      />
    </div>
    <div class="min-w-0" role="group" aria-labelledby="webhook-url">
      <Snippet
        class="h-8 justify-center rounded-lg py-0"
        text={webhook?.url ?? 'Loading...'}
      />
    </div>
    <span class="text-sm" id="webhook-workflow">
      GitHub Actions steps, with an
      <a class="underline" href="/registry/tokens">access token</a> in the
      secret <code>KUIPER_TOKEN</code>
    </span>
    <div class="min-w-0" role="group" aria-labelledby="webhook-workflow">
      <Snippet
        class="rounded-lg py-1.5 [&>button]:top-0.5 [&>button]:bottom-auto [&>button]:my-0"
        text={steps.split('\n')}
      />
    </div>
    <span class="text-sm" id="webhook-curl">Example</span>
    <div class="min-w-0" role="group" aria-labelledby="webhook-curl">
      <Snippet class="h-8 justify-center rounded-lg py-0" text={command} />
    </div>
  </div>
{:else}
  <p>The webhook is not available.</p>
{/if}
