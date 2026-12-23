<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import FormSwitch from '@profidev/pleiades/components/form/form-switch.svelte';
  import FormTags from '@profidev/pleiades/components/form/form-tags.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import z from 'zod';
  import type { ProviderInfo } from '#lib/client/index.ts';
  import { OFF, OIDC_DEFAULT_KEYS, providerOptions } from '../spec';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    providers: ProviderInfo[];
  }

  const { providers, ...props }: Props = $props();

  // svelte-ignore state_referenced_locally
  const { form } = props.formData;
  const enabled = (claim: string) => ($form[claim]?.[0] ?? OFF) !== OFF;

  const email = (value: string) => z.email().safeParse(value.trim()).data;

  const port = (value: string) =>
    /^\d+$/.test(value) && Number(value) > 0 && Number(value) < 65_536
      ? value
      : undefined;
</script>

<FormSelect
  {...props}
  key="oidc"
  label="OIDC login"
  single
  data={providerOptions(providers, 'OidcProvider')}
/>
{#if enabled('oidc')}
  <FormTags
    {...props}
    key="oidcGroups"
    label="Groups allowed to log in"
    placeholder="Group name"
  />
  <FormTags
    {...props}
    key="oidcUsers"
    label="Users allowed to log in"
    placeholder="Email"
    validate={email}
  />
  <FormSwitch
    {...props}
    key="forwardAuth"
    label="Login in front of the app (forward auth)"
  />
  <FormSwitch {...props} key="appLogin" label="The app logs in itself" />
  {#if $form.appLogin}
    <FormInput
      {...props}
      key="redirectPath"
      label="Redirect path"
      placeholder="/auth/callback"
    />
    <div class="grid gap-2 sm:grid-cols-2">
      <FormInput
        {...props}
        key="clientIdKey"
        label="Client ID variable"
        placeholder={OIDC_DEFAULT_KEYS.clientIdKey}
      />
      <FormInput
        {...props}
        key="clientSecretKey"
        label="Client secret variable"
        placeholder={OIDC_DEFAULT_KEYS.clientSecretKey}
      />
    </div>
  {/if}
{/if}

<FormSelect
  {...props}
  key="network"
  label="Egress policy"
  single
  data={providerOptions(providers, 'NetworkPolicyProvider')}
/>
{#if enabled('network')}
  <FormTags
    {...props}
    key="egressPorts"
    label="Allowed egress ports"
    placeholder="443"
    validate={port}
  />
{/if}
