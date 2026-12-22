<script lang="ts">
  import { goto } from '$app/navigation';
  import MultiStepForm from '@profidev/pleiades/components/form/multistep-form.svelte';
  import type { Stage } from '@profidev/pleiades/components/form/types';
  import { toast } from '@profidev/pleiades/components/util/general';
  import type { Principals, ProviderInfo } from '#lib/client/index.ts';
  import Configuration from './Configuration.svelte';
  import General from './General.svelte';
  import Integrations from './Integrations.svelte';
  import { type CreateForm, submitCreate } from './submit';
  import type { CreateData } from './types';

  const { data } = $props();

  let providers: ProviderInfo[] = $state([]);
  let principals: Principals | undefined = $state();

  $effect(() => {
    data.providers.then((p) => {
      providers = p;
    });
  });

  $effect(() => {
    data.principals.then((p) => {
      principals = p;
    });
  });

  const stages: Stage<CreateData>[] = [
    { content: General, data: {}, title: 'App' },
    { content: Configuration, data: {}, title: 'Configuration' },
    { content: Integrations, data: {}, title: 'Integrations' }
  ];

  const submit = async (raw: object) => {
    const result = await submitCreate(raw as CreateForm);
    if ('error' in result) return result;
    toast.success('App created, it is being deployed.');
    setTimeout(() => goto(result.path));
  };
</script>

<MultiStepForm
  {stages}
  onsubmit={submit}
  data={{ principals, providers }}
  cancelHref="/apps"
  class="w-180"
/>
