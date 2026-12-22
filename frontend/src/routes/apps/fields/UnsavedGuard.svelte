<script lang="ts">
  import { beforeNavigate, goto } from '$app/navigation';
  import * as AlertDialog from '@profidev/pleiades/components/ui/alert-dialog';
  import type { SuperForm } from '@profidev/pleiades/components/form/types';
  import { onMount, tick } from 'svelte';

  interface Props {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    formData: SuperForm<any>;
    /** Changes after each successful save, the form is clean again. */
    saved: number;
  }

  const { formData, saved }: Props = $props();
  const { form } = $derived(formData);

  let snapshot: string | undefined = $state();
  let leaving: URL | undefined = $state();
  let discard = false;

  const take = () => tick().then(() => (snapshot = JSON.stringify($form)));
  // after mount: field components fill defaults (like the first port) on mount
  onMount(take);
  $effect(() => {
    if (saved) take();
  });

  let dirty = $derived(
    snapshot !== undefined && JSON.stringify($form) !== snapshot
  );

  beforeNavigate((nav) => {
    if (!dirty || discard) return;
    // closing or reloading the page: the browser asks itself
    nav.cancel();
    if (nav.type !== 'leave' && nav.to) leaving = nav.to.url;
  });
</script>

<AlertDialog.Root
  open={leaving !== undefined}
  onOpenChange={(open) => {
    if (!open) leaving = undefined;
  }}
>
  <AlertDialog.Content>
    <AlertDialog.Header>
      <AlertDialog.Title>Discard unsaved changes?</AlertDialog.Title>
      <AlertDialog.Description>
        The changes of this section are lost when you leave it.
      </AlertDialog.Description>
    </AlertDialog.Header>
    <AlertDialog.Footer>
      <AlertDialog.Cancel>Stay</AlertDialog.Cancel>
      <AlertDialog.Action
        onclick={async () => {
          const url = leaving;
          leaving = undefined;
          if (!url) return;
          discard = true;
          await goto(url);
          discard = false;
        }}
      >
        Discard
      </AlertDialog.Action>
    </AlertDialog.Footer>
  </AlertDialog.Content>
</AlertDialog.Root>
