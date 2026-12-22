<script lang="ts">
  import Info from '@lucide/svelte/icons/info';
  import * as Tooltip from '@profidev/pleiades/components/ui/tooltip';

  interface Props {
    /** What the icon explains, for screen readers. */
    label: string;
    text: string;
  }

  const { label, text }: Props = $props();
</script>

<Tooltip.Provider>
  <Tooltip.Root>
    <Tooltip.Trigger
      type="button"
      class="text-muted-foreground cursor-help"
      aria-label="About {label}"
    >
      <Info class="size-4" />
    </Tooltip.Trigger>
    <Tooltip.Content class="max-w-80">{text}</Tooltip.Content>
  </Tooltip.Root>
</Tooltip.Provider>
