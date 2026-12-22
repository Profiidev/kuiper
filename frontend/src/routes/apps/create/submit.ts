import { createApp } from '#lib/client/index.ts';
import { type SettingsForm, reformatData } from '../schema.svelte';

export type CreateForm = SettingsForm & {
  name: string;
  secrets: { key: string; value: string }[];
};

/** Creates the app; returns the error to show or the path of the new app. */
export const submitCreate = async (
  form: CreateForm
): Promise<{ error: string } | { path: string }> => {
  const res = await createApp({
    body: {
      name: form.name,
      secrets: Object.fromEntries(
        form.secrets.map((s) => [s.key.trim(), s.value])
      ),
      spec: reformatData(form)
    }
  });
  if (res.data) {
    return { path: `/apps/${res.data.name}` };
  }
  switch (res.response?.status) {
    case 409: {
      return { error: 'An app with this name already exists.' };
    }
    case 403: {
      return { error: 'You are not allowed to create apps.' };
    }
    case 400: {
      return { error: `Invalid app: ${String(res.error)}` };
    }
    default: {
      return { error: 'Error creating app.' };
    }
  }
};
