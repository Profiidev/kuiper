<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormTextarea from '@profidev/pleiades/components/form/form-textarea.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    readonly?: boolean;
  }

  const { readonly = false, ...props }: Props = $props();
</script>

<FormInput
  {...props}
  key="image"
  label="Image"
  placeholder="ghcr.io/owner/app:latest"
  disabled={readonly}
/>
<FormInput
  {...props}
  key="replicas"
  label="Replicas"
  type="number"
  min="0"
  disabled={readonly}
/>
<FormInput
  {...props}
  key="command"
  label="Command (optional, replaces the entrypoint)"
  placeholder="/app/server --port 8080"
  disabled={readonly}
/>
<FormTextarea
  {...props}
  key="ports"
  label="Ports, one name:port per line"
  placeholder="http:8080"
  class="font-mono"
  disabled={readonly}
/>
<FormTextarea
  {...props}
  key="hosts"
  label="Hosts, one per line: host [/path[@port]] [cert=name] [dns=name] [proxied=true|false]"
  placeholder="app.example.com"
  class="font-mono"
  disabled={readonly}
/>
