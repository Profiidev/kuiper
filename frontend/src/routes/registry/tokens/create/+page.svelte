<script lang="ts">
  import { goto } from '$app/navigation';
  import MultiStepForm from '@profidev/pleiades/components/form/multistep-form.svelte';
  import type { Stage } from '@profidev/pleiades/components/form/types';
  import { toast } from '@profidev/pleiades/components/util/general';
  import { createAccessToken } from '#lib/client/index.ts';
  import { NEW_TOKEN_KEY, reformatData, tokenSettings } from '../schema.svelte';
  import type z from 'zod';
  import Access from './Access.svelte';
  import Information from './Information.svelte';

  const { data } = $props();

  let apps: string[] = $state([]);
  $effect(() => {
    data.apps.then((a) => (apps = a));
  });

  const stages: Stage<{ apps: string[] }>[] = [
    { content: Information, data: {}, title: 'Create Access Token' },
    { content: Access, data: {}, title: 'App Access' }
  ];

  const submit = async (raw: object) => {
    const res = await createAccessToken({
      body: reformatData(raw as z.infer<typeof tokenSettings>)
    });
    if (!res.data) return { error: 'Failed to create the token' };
    toast.success('Token created');
    // shown once on the token page, never stored on the server
    sessionStorage.setItem(NEW_TOKEN_KEY, res.data.token);
    const { id } = res.data.info;
    setTimeout(() => goto(`/registry/tokens/${id}`));
  };
</script>

<MultiStepForm
  {stages}
  onsubmit={submit}
  data={{ apps }}
  cancelHref="/registry/tokens"
  class="w-140"
/>
