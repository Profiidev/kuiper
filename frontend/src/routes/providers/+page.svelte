<script lang="ts">
  import Table from '@profidev/pleiades/components/table/clean-table.svelte';
  import { columns } from './table.svelte';

  const { data } = $props();
</script>

<div class="p-4">
  <div class="ml-7 md:m-0">
    <h3 class="text-xl font-medium">Providers</h3>
    <p class="text-muted-foreground text-sm">
      Providers are cluster resources, change them with kubectl or GitOps.
    </p>
  </div>
  <Table
    data={data.providers}
    {columns}
    class="mt-4"
    searchColumns={['name', 'kind', 'variant']}
  />
</div>
