<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormSwitch from '@profidev/pleiades/components/form/form-switch.svelte';
  import FormTags from '@profidev/pleiades/components/form/form-tags.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { Port } from '#lib/client/index.ts';
  import { NO_PORT, portOptions } from '../spec';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    /** Defined ports; the ports of this form when omitted. */
    ports?: Port[];
    /** Registry login secrets of the apps namespace. */
    pullSecrets: string[];
  }

  const { ports: definedPorts, pullSecrets, ...props }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { form } = props.formData;
  const ports: Port[] = $derived(definedPorts ?? $form.ports ?? []);
  // a chosen secret that was deleted since stays visible
  const pullSecretOptions = $derived(
    [...new Set([...pullSecrets, ...($form.imagePullSecrets ?? [])])].map(
      (name) => ({ label: name, value: name })
    )
  );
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

<div class="grid gap-2 sm:grid-cols-2">
  <FormTags
    {...props}
    key="command"
    label="Command (replaces entrypoint)"
    placeholder="/app/server"
  />
  <FormTags {...props} key="args" label="Arguments" placeholder="--port" />
</div>

{#each probes as probe (probe.key)}
  <FormSwitch {...props} key="{probe.key}.enabled" label={probe.label} />
  <!-- always shown, so switching a probe keeps the height -->
  {@const off = props.disabled || !$form[probe.key]?.enabled}
  <div class="grid gap-2 sm:grid-cols-2">
    <FormInput
      {...props}
      disabled={off}
      key="{probe.key}.path"
      label="Path"
      placeholder="/health"
    />
    <FormSelect
      {...props}
      disabled={off}
      key="{probe.key}.port"
      label="Port"
      single
      data={portOptions(ports)}
    />
  </div>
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

<FormSelect
  {...props}
  key="imagePullSecrets"
  label="Image pull secrets"
  placeholder="Registry login secrets"
  data={pullSecretOptions}
/>
