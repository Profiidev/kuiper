<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormSwitch from '@profidev/pleiades/components/form/form-switch.svelte';
  import FormTags from '@profidev/pleiades/components/form/form-tags.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { Port } from '#lib/client/index.ts';
  import { NO_PORT, portOptions } from '../spec';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    /** Defined ports; the ports of this form when omitted. */
    ports?: Port[];
  }

  const { ports: definedPorts, ...props }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { form } = props.formData;
  const ports: Port[] = $derived(definedPorts ?? $form.ports ?? []);
  const first = $derived(ports.find((p) => p.name)?.name ?? NO_PORT);

  // Probes without a port yet check the first port, once one is defined
  $effect(() => {
    for (const key of ['liveness', 'readiness']) {
      if (first && !$form[key]?.port?.[0]) {
        $form[key] = { ...$form[key], port: [first] };
      }
    }
  });

  const probes = [
    { key: 'readiness', label: 'Readiness probe (traffic only when ready)' },
    { key: 'liveness', label: 'Liveness probe (restart when failing)' }
  ];
  const resources = [
    { key: 'requestsCpu', label: 'CPU request', placeholder: '100m' },
    { key: 'limitsCpu', label: 'CPU limit', placeholder: '1' },
    { key: 'requestsMemory', label: 'Memory request', placeholder: '128Mi' },
    { key: 'limitsMemory', label: 'Memory limit', placeholder: '512Mi' }
  ];
</script>

<FormTags
  {...props}
  key="command"
  label="Command (replaces the entrypoint)"
  placeholder="/app/server"
/>
<FormTags {...props} key="args" label="Arguments" placeholder="--port" />

{#each probes as probe (probe.key)}
  <FormSwitch {...props} key="{probe.key}.enabled" label={probe.label} />
  {#if $form[probe.key]?.enabled}
    <div class="grid gap-2 sm:grid-cols-2">
      <FormInput
        {...props}
        key="{probe.key}.path"
        label="Path"
        placeholder="/health"
      />
      <FormSelect
        {...props}
        key="{probe.key}.port"
        label="Port"
        single
        data={portOptions(ports)}
      />
    </div>
  {/if}
{/each}

<div class="grid gap-2 sm:grid-cols-2">
  {#each resources as r (r.key)}
    <FormInput
      {...props}
      key="resources.{r.key}"
      label={r.label}
      placeholder={r.placeholder}
    />
  {/each}
</div>

<FormTags
  {...props}
  key="imagePullSecrets"
  label="Image pull secrets (in the apps namespace)"
  placeholder="registry-credentials"
/>

<RowList
  {...props}
  key="secretFiles"
  label="Secrets mounted as files"
  addLabel="Add secret file"
  columns="1fr 1fr"
  newRow={() => ({ key: '', path: '' })}
>
  {#snippet row(i)}
    <FormInput
      {...props}
      key="secretFiles[{i}].key"
      aria-label="Secret key"
      placeholder="TLS_KEY"
    />
    <FormInput
      {...props}
      key="secretFiles[{i}].path"
      aria-label="Mount path"
      placeholder="/run/secrets/tls.key"
    />
  {/snippet}
</RowList>
