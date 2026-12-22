<script lang="ts">
  import type { SuperForm } from '@profidev/pleiades/components/form/types';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    /** Fields of the sections that are not shown, by section title. */
    hidden: { title: string; keys: string[] }[];
  }

  const { formData, hidden }: Props = $props();
  const { errors } = $derived(formData);

  const leaves = (value: unknown): string[] => {
    if (typeof value === 'string') return [value];
    if (Array.isArray(value)) return value.flatMap(leaves);
    if (value && typeof value === 'object') {
      return Object.values(value).flatMap(leaves);
    }
    return [];
  };

  // errors of fields that are not shown, else saving fails without a visible reason
  let messages = $derived(
    hidden.flatMap(({ keys, title }) =>
      keys.flatMap((key) => leaves($errors[key]).map((m) => `${title}: ${m}`))
    )
  );
</script>

{#each [...new Set(messages)] as message (message)}
  <p class="text-destructive text-sm" data-testid="other-error">{message}</p>
{/each}
