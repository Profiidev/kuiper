<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormSwitch from '@profidev/pleiades/components/form/form-switch.svelte';
  import FormTags from '@profidev/pleiades/components/form/form-tags.svelte';
  import FormTextarea from '@profidev/pleiades/components/form/form-textarea.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { Principals, ProviderInfo } from '#lib/client/index.ts';
  import { providerOptions } from '../spec';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    providers: ProviderInfo[];
    principals?: Principals;
    readonly?: boolean;
  }

  const { providers, principals, readonly = false, ...props }: Props = $props();

  const claims = [
    { key: 'database', kind: 'DatabaseProvider', label: 'Database' },
    { key: 'storage', kind: 'StorageProvider', label: 'S3 storage' },
    { key: 'oidc', kind: 'OidcProvider', label: 'OIDC login' },
    { key: 'network', kind: 'NetworkPolicyProvider', label: 'Egress policy' }
  ];
</script>

<FormSelect
  {...props}
  key="ingress"
  label="Ingress"
  single
  data={providerOptions(providers, 'IngressProvider', false)}
  disabled={readonly}
/>
{#each claims as claim (claim.key)}
  <FormSelect
    {...props}
    key={claim.key}
    label={claim.label}
    single
    data={providerOptions(providers, claim.kind)}
    disabled={readonly}
  />
{/each}
<FormTags
  {...props}
  key="oidcGroups"
  label="OIDC groups allowed to log in"
  placeholder="Group name"
  disabled={readonly}
/>
<FormSwitch
  {...props}
  key="forwardAuth"
  label="Require OIDC login in front of the app (forward auth)"
  disabled={readonly}
/>
<FormInput
  {...props}
  key="egressPorts"
  label="Allowed egress ports"
  placeholder="443, 587"
  disabled={readonly}
/>
{#if principals}
  <FormSelect
    {...props}
    key="users"
    label="Users with access"
    data={principals.users.map((u) => ({ label: u.name, value: u.uuid }))}
    disabled={readonly}
  />
  <FormSelect
    {...props}
    key="groups"
    label="Groups with access"
    data={principals.groups.map((g) => ({ label: g.name, value: g.uuid }))}
    disabled={readonly}
  />
{/if}
<FormTextarea
  {...props}
  key="advanced"
  label="Advanced settings (JSON: files, probes, resources, secret files, ...)"
  class="min-h-32 font-mono"
  disabled={readonly}
/>
