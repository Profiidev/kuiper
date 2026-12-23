<script lang="ts" generics="S extends FormRecord = FormRecord">
  // The Pleiades FormDateInput needs a date, an expiry may be empty
  import CalendarIcon from '@lucide/svelte/icons/calendar';
  import X from '@lucide/svelte/icons/x';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import * as Calendar from '@profidev/pleiades/components/ui/calendar';
  import * as Form from '@profidev/pleiades/components/ui/form';
  import * as Popover from '@profidev/pleiades/components/ui/popover';
  import type {
    FormPath,
    FormRecord,
    SuperForm
  } from '@profidev/pleiades/components/form/types';
  import {
    type DateValue,
    fromDate,
    getLocalTimeZone,
    toCalendarDate,
    today
  } from '@internationalized/date';
  import { fieldProxy } from 'sveltekit-superforms';

  interface Props {
    formData: SuperForm<S>;
    key: FormPath<S>;
    label: string;
    disabled?: boolean;
  }

  const { formData: form, key, label, disabled }: Props = $props();

  let open = $state(false);
  let field = $derived(fieldProxy(form, key));
  let value = $derived(
    $field instanceof Date
      ? toCalendarDate(fromDate($field, getLocalTimeZone()))
      : undefined
  );

  const set = (date: DateValue | undefined) => {
    field.set((date?.toDate(getLocalTimeZone()) ?? undefined) as typeof $field);
    open = false;
  };
</script>

<Form.Field {form} name={key} class="mt-2 flex w-full flex-col">
  <Form.Control>
    {#snippet children({ props })}
      <Form.Label>{label}</Form.Label>
      <div class="flex gap-2">
        <Popover.Root bind:open>
          <Popover.Trigger {...props} {disabled}>
            {#snippet child({ props: trigger })}
              <Button
                {...trigger}
                variant="outline"
                class="grow cursor-pointer justify-between font-normal"
              >
                {value
                  ? value.toDate(getLocalTimeZone()).toLocaleDateString()
                  : 'Never'}
                <CalendarIcon />
              </Button>
            {/snippet}
          </Popover.Trigger>
          <Popover.Content class="w-auto overflow-hidden p-0" align="start">
            <Calendar.Calendar
              type="single"
              {value}
              captionLayout="dropdown"
              minValue={today(getLocalTimeZone())}
              onValueChange={set}
            />
          </Popover.Content>
        </Popover.Root>
        {#if value}
          <Button
            variant="outline"
            size="icon"
            class="cursor-pointer"
            aria-label="Never expires"
            {disabled}
            onclick={() => set(undefined)}
          >
            <X />
          </Button>
        {/if}
      </div>
    {/snippet}
  </Form.Control>
  <Form.FieldErrors />
</Form.Field>
