<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import RowList from './RowList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
  }

  const props: Props = $props();

  const accessModes = [
    { label: 'One node (ReadWriteOnce)', value: 'ReadWriteOnce' },
    { label: 'Many nodes (ReadWriteMany)', value: 'ReadWriteMany' }
  ];
</script>

<RowList
  {...props}
  key="volumes"
  label="Volumes"
  addLabel="Add volume"
  newRow={() => ({
    accessMode: ['ReadWriteOnce'],
    mountPath: '',
    name: '',
    size: '1Gi',
    storageClass: ''
  })}
>
  {#snippet row(i)}
    <div class="grid gap-2 sm:grid-cols-2">
      <FormInput
        {...props}
        key="volumes[{i}].name"
        label="Name"
        placeholder="data"
      />
      <FormInput
        {...props}
        key="volumes[{i}].mountPath"
        label="Mount path"
        placeholder="/data"
      />
      <FormInput
        {...props}
        key="volumes[{i}].size"
        label="Size"
        placeholder="1Gi"
      />
      <FormSelect
        {...props}
        key="volumes[{i}].accessMode"
        label="Access"
        single
        data={accessModes}
      />
      <FormInput
        {...props}
        key="volumes[{i}].storageClass"
        label="Storage class (cluster default if empty)"
        placeholder="local-path"
      />
    </div>
  {/snippet}
</RowList>
