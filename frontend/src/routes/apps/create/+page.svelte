<script lang="ts">
  import { goto } from '$app/navigation';
  import MultiStepForm from '@profidev/pleiades/components/form/multistep-form.svelte';
  import type { Stage } from '@profidev/pleiades/components/form/types';
  import { toast } from '@profidev/pleiades/components/util/general';
  import type {
    Port,
    Principals,
    ProviderInfo,
    StorageClassInfo
  } from '#lib/client/index.ts';
  import AdvancedStage from './AdvancedStage.svelte';
  import AppStage from './AppStage.svelte';
  import ConfigStage from './ConfigStage.svelte';
  import SecretsStage from './SecretsStage.svelte';
  import IntegrationsStage from './IntegrationsStage.svelte';
  import RoutingStage from './RoutingStage.svelte';
  import StorageStage from './StorageStage.svelte';
  import { type CreateForm, submitCreate } from './submit';
  import type { CreateData } from './types';

  const { data } = $props();

  let providers: ProviderInfo[] = $state([]);
  let principals: Principals | undefined = $state();
  let storageClasses: StorageClassInfo[] = $state([]);
  let pullSecrets: string[] = $state([]);

  $effect(() => {
    data.providers.then((p) => {
      providers = p;
    });
  });

  $effect(() => {
    data.pullSecrets.then((s) => {
      pullSecrets = s;
    });
  });

  $effect(() => {
    data.storageClasses.then((c) => {
      storageClasses = c;
    });
  });

  $effect(() => {
    data.principals.then((p) => {
      principals = p;
    });
  });

  // state, so later steps see the ports the first step stored
  const stages: Stage<CreateData>[] = $state([
    { content: AppStage, data: {}, title: 'App' },
    { content: RoutingStage, data: {}, title: 'Routing' },
    { content: ConfigStage, data: {}, title: 'Config' },
    { content: SecretsStage, data: {}, title: 'Secrets' },
    { content: StorageStage, data: {}, title: 'Storage' },
    { content: IntegrationsStage, data: {}, title: 'Integrations' },
    { content: AdvancedStage, data: {}, title: 'Advanced' }
  ]);
  const ports = () => (stages[0].data as { ports?: Port[] }).ports ?? [];

  // Every step is at least as high as the tallest of the first four, the buttons stay at the bottom
  const sameHeight = [
    'min-h-172',
    '[&>[data-slot=card-content]]:flex [&>[data-slot=card-content]]:grow',
    '[&>[data-slot=card-content]>form]:flex [&>[data-slot=card-content]>form]:grow [&>[data-slot=card-content]>form]:flex-col',
    '[&_[data-slot=card-footer]]:mt-auto'
  ].join(' ');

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
  data={{ ports, principals, providers, pullSecrets, storageClasses }}
  cancelHref="/apps"
  class="w-180 {sameHeight}"
/>
