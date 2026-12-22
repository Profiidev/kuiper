<script lang="ts">
  import Plus from '@lucide/svelte/icons/plus';
  import Trash from '@lucide/svelte/icons/trash';
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import * as Card from '@profidev/pleiades/components/ui/card';
  import { arrayProxy } from 'sveltekit-superforms';
  import type { Port, ProviderInfo } from '#lib/client/index.ts';
  import {
    DEFAULT,
    FIRST_PORT,
    INHERIT,
    portOptions,
    providerOptions
  } from '../spec';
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
  const { values: hosts } = arrayProxy(props.formData, 'hosts');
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
  data={providerOptions(providers, 'IngressProvider', false)}
/>

<div class="flex flex-col gap-3">
  <span class="text-sm font-medium">Hosts</span>
  {#each $hosts as _, i (i)}
    <Card.Root class="gap-3 py-4" aria-label="Host {i + 1}">
      <Card.Content class="flex flex-col gap-3 px-4">
        <div class="grid grid-cols-[1fr_2.25rem] items-start gap-2">
          <FormInput
            {...props}
            key="hosts[{i}].host"
            label="Host"
            placeholder="app.example.com"
          />
          <Button
            size="icon"
            type="button"
            variant="destructive"
            class="mt-5.5 cursor-pointer"
            aria-label="Remove host {i + 1}"
            disabled={props.disabled}
            onclick={() => {
              $hosts = $hosts.filter((_h: unknown, j: number) => j !== i);
            }}
          >
            <Trash />
          </Button>
        </div>
        <div class="grid gap-2 sm:grid-cols-3">
          <FormSelect
            {...props}
            key="hosts[{i}].cert"
            label="Certificate"
            single
            data={providerOptions(providers, 'CertProvider', false)}
          />
          <FormSelect
            {...props}
            key="hosts[{i}].dns"
            label="DNS"
            single
            data={providerOptions(providers, 'DnsProvider', false)}
          />
          <FormSelect
            {...props}
            key="hosts[{i}].proxied"
            label="Proxy"
            single
            data={proxied}
          />
        </div>
        <RowList
          {...props}
          key="hosts[{i}].paths"
          label="Paths (none: / to the first port)"
          addLabel="Add path"
          columns="1fr 1fr"
          labelled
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
      </Card.Content>
    </Card.Root>
  {/each}
  <Button
    type="button"
    variant="outline"
    size="sm"
    class="w-fit cursor-pointer"
    disabled={props.disabled}
    onclick={() => {
      $hosts = [
        ...$hosts,
        {
          cert: [DEFAULT],
          dns: [DEFAULT],
          host: '',
          paths: [],
          proxied: [INHERIT]
        }
      ];
    }}
  >
    <Plus />
    Add host
  </Button>
</div>
