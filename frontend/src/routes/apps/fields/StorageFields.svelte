<script lang="ts">
  import FormInput from '@profidev/pleiades/components/form/form-input.svelte';
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { StorageClassInfo } from '#lib/client/index.ts';
  import { CLUSTER_DEFAULT, storageClassOptions } from '../spec';
  import CardList from './CardList.svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    storageClasses: StorageClassInfo[];
  }

  const { storageClasses, ...props }: Props = $props();

  const accessModes = [
    { label: 'One node (ReadWriteOnce)', value: 'ReadWriteOnce' },
    { label: 'Many nodes (ReadWriteMany)', value: 'ReadWriteMany' }
  ];
</script>

<CardList
  {...props}
  key="volumes"
  label="Volumes"
  item="Volume"
  addLabel="Add volume"
  height="h-86"
  newItem={() => ({
    accessMode: ['ReadWriteOnce'],
    mountPath: '',
    name: '',
    size: '1Gi',
    storageClass: [CLUSTER_DEFAULT]
  })}
>
  {#snippet head(i)}
    <FormInput
      {...props}
      key="volumes[{i}].name"
      label="Name"
      placeholder="data"
    />
  {/snippet}
  {#snippet body(i)}
    <div class="grid gap-2 sm:grid-cols-2">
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
      <FormSelect
        {...props}
        key="volumes[{i}].storageClass"
        label="Storage class"
        single
        data={storageClassOptions(storageClasses)}
      />
    </div>
  {/snippet}
</CardList>
