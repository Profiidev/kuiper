<script lang="ts">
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

<FormTextarea
  {...props}
  key="env"
  label="Environment, one KEY=value per line"
  placeholder="LOG_LEVEL=info"
  class="font-mono"
  disabled={readonly}
/>
<FormTextarea
  {...props}
  key="generate"
  label="Generated secrets, one KEY[:length] per line, created once"
  placeholder="SECRET_KEY_BASE:64"
  class="font-mono"
  disabled={readonly}
/>
<FormTextarea
  {...props}
  key="external"
  label="Secrets from a secret provider: path [KEY,...] [provider=name]"
  placeholder="apps/my-app"
  class="font-mono"
  disabled={readonly}
/>
<FormTextarea
  {...props}
  key="volumes"
  label="Volumes, one name:/mount/path:size per line"
  placeholder="data:/data:1Gi"
  class="font-mono"
  disabled={readonly}
/>
