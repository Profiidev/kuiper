<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { Port, ProviderInfo } from '#lib/client/index.ts';
  import {
    DEFAULT,
    FIRST_PORT,
    INHERIT,
    OFF,
    dnsProxy,
    portOptions,
    providerOptions
  } from '../spec';
  import CardList from './CardList.svelte';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    providers: ProviderInfo[];
    /** Defined ports; the ports of this form when omitted. */
    ports?: Port[];
  }

  const { providers, ports: definedPorts, ...props }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { form } = props.formData;
  const ports = $derived(definedPorts ?? $form.ports ?? []);

  const proxied = [
    { label: 'Provider default', value: INHERIT },
    { label: 'Proxied', value: 'true' },
    { label: 'Not proxied', value: 'false' }
  ];
</script>

<FormSelect
  {...props}
  key="ingress"
  label="Ingress provider"
  single
  data={providerOptions(providers, 'IngressProvider')}
/>

<!-- without an ingress provider no host is exposed -->
<div class="flex flex-col" hidden={$form.ingress?.[0] === OFF}>
  <CardList
    {...props}
    key="hosts"
    label="Hosts"
    item="Host"
    addLabel="Add host"
    height="h-86"
    newItem={() => ({
      cert: [DEFAULT],
      dns: [DEFAULT],
      host: '',
      // a host almost always routes somewhere, so start with one path
      paths: [{ path: '/', port: [FIRST_PORT] }],
      proxied: [INHERIT]
    })}
  >
    {#snippet head(i)}
      <FormInput
        {...props}
        key="hosts[{i}].host"
        label="Host"
        placeholder="app.example.com"
      />
    {/snippet}
    {#snippet body(i)}
      {@const proxy = dnsProxy(
        providers,
        ($form.hosts[i] as { dns: string[] }).dns[0] ?? ''
      )}
      <div class={['grid gap-2', proxy ? 'sm:grid-cols-3' : 'sm:grid-cols-2']}>
        <FormSelect
          {...props}
          key="hosts[{i}].cert"
          label="Certificate"
          single
          data={providerOptions(providers, 'CertProvider')}
        />
        <FormSelect
          {...props}
          key="hosts[{i}].dns"
          label="DNS"
          single
          data={providerOptions(providers, 'DnsProvider')}
        />
        <!-- only DNS providers with a proxy setting, e.g. Cloudflare -->
        {#if proxy}
          <FormSelect
            {...props}
            key="hosts[{i}].proxied"
            label="DNS proxy"
            single
            data={proxied}
          />
        {/if}
      </div>
      <RowList
        {...props}
        key="hosts[{i}].paths"
        label="Paths (none: / to the first port)"
        addLabel="Add path"
        columns="1fr 1fr"
        labelled
        scroll="h-20"
        newRow={() => ({ path: '/', port: [FIRST_PORT] })}
      >
        {#snippet row(j)}
          <FormInput
            {...props}
            key="hosts[{i}].paths[{j}].path"
            label="Path"
            placeholder="/api"
          />
          <FormSelect
            {...props}
            key="hosts[{i}].paths[{j}].port"
            label="Port"
            single
            data={portOptions(ports)}
          />
        {/snippet}
      </RowList>
    {/snippet}
  </CardList>
</div>
