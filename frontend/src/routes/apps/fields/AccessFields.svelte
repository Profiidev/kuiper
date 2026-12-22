<script lang="ts">
  import FormSelect from '@profidev/pleiades/components/form/form-select.svelte';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import type { Principals } from '#lib/client/index.ts';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    disabled: boolean;
    principals: Principals;
  }

  const { principals, ...props }: Props = $props();
</script>

<FormSelect
  {...props}
  key="users"
  label="Users with access"
  data={principals.users.map((u) => ({ label: u.name, value: u.uuid }))}
/>
<FormSelect
  {...props}
  key="groups"
  label="Groups with access"
  data={principals.groups.map((g) => ({ label: g.name, value: g.uuid }))}
/>
