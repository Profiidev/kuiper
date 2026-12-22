<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
  }

  const props: Props = $props();
</script>

<FormInput
  {...props}
  key="image"
  label="Image"
  placeholder="ghcr.io/owner/app:latest"
/>
<FormInput {...props} key="replicas" label="Replicas" type="number" min={0} />
<RowList
  {...props}
  key="ports"
  label="Ports"
  addLabel="Add port"
  columns="1fr 8rem"
  scroll
  newRow={() => ({ name: '', port: 80 })}
>
  {#snippet row(i)}
    <FormInput
      {...props}
      key="ports[{i}].name"
      aria-label="Port name"
      placeholder="http"
    />
    <FormInput
      {...props}
      key="ports[{i}].port"
      aria-label="Port"
      type="number"
      min={1}
      max={65535}
    />
  {/snippet}
</RowList>
