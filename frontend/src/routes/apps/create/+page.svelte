<script lang="ts">
  import { goto } from '$app/navigation';
  import MultiStepForm from '@profidev/pleiades/components/form/multistep-form.svelte';
  import type { Stage } from '@profidev/pleiades/components/form/types';
  import { toast } from '@profidev/pleiades/components/util/general';
  import type {
    Port,
    ProviderInfo,
    StorageClassInfo
  } from '#lib/client/index.ts';
  import AdvancedStage from './AdvancedStage.svelte';
  import AppStage from './AppStage.svelte';
  import ConfigStage from './ConfigStage.svelte';
  import SecretsStage from './SecretsStage.svelte';
  import DataStage from './DataStage.svelte';
  import LoginStage from './LoginStage.svelte';
  import RoutingStage from './RoutingStage.svelte';
  import StorageStage from './StorageStage.svelte';
  import { registryImage, reservedNames } from '#routes/registry/format.ts';
  import { type CreateForm, submitCreate } from './submit';
  import type { CreateData } from './types';

  const { data } = $props();

  let providers: ProviderInfo[] = $state([]);
  let storageClasses: StorageClassInfo[] = $state([]);
  let pullSecrets: string[] = $state([]);
  let registry = $state({ host: '', names: [] as string[] });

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

  // state, so later steps see the ports the first step stored
  const stages: Stage<CreateData>[] = $state([
    { content: AppStage, data: {}, title: 'App' },
    { content: RoutingStage, data: {}, title: 'Routing' },
    { content: ConfigStage, data: {}, title: 'Config' },
    { content: SecretsStage, data: {}, title: 'Secrets' },
    { content: StorageStage, data: {}, title: 'Storage' },
    { content: DataStage, data: {}, title: 'Database and S3' },
    { content: LoginStage, data: {}, title: 'Login and network' },
    { content: AdvancedStage, data: {}, title: 'Advanced' }
  ]);
  const ports = () => (stages[0].data as { ports?: Port[] }).ports ?? [];

  $effect(() => {
    Promise.all([data.registry, data.user]).then(([[host, repos], user]) => {
      registry = { host, names: reservedNames(repos, user.uuid) };
      // Create app on the images page opens the form with the pushed name filled in
      if (data.reserved && registry.names.includes(data.reserved)) {
        stages[0] = {
          ...stages[0],
          data: {
            image: registryImage(host, data.reserved),
            name: data.reserved
          }
        };
      }
    });
  });

  // Every step is at least as high as the tallest of the first four, the buttons stay at the bottom
  const sameHeight = [
    'min-h-172',
    '[&>[data-slot=card-content]]:flex [&>[data-slot=card-content]]:grow',
    '[&>[data-slot=card-content]>form]:flex [&>[data-slot=card-content]>form]:grow [&>[data-slot=card-content]>form]:flex-col',
    '[&_[data-slot=card-footer]]:mt-auto'
  ].join(' ');

  const submit = async (raw: object) => {
    const result = await submitCreate(raw as CreateForm, registry.host);
    if ('error' in result) return result;
    toast.success('App created, it is being deployed.');
    setTimeout(() => goto(result.path));
  };
</script>

<MultiStepForm
  {stages}
  onsubmit={submit}
  data={{ ports, providers, pullSecrets, registry, storageClasses }}
  cancelHref="/apps"
  class="w-180 {sameHeight}"
/>
