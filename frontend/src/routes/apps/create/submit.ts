import { type AppSpec, createApp } from '#lib/client/index.ts';
import { type SettingsForm, reformatData } from '../schema.svelte';
import { FieldError, errorMessage, parseEnv } from '../spec';

export type CreateForm = SettingsForm & {
  name: string;
  secrets: string;
};

/** Creates the app; returns the error to show or the path of the new app. */
export const submitCreate = async (
  form: CreateForm
): Promise<{ error: string } | { path: string }> => {
  let parsed: { spec: AppSpec; secrets: Record<string, string> } | undefined =
    undefined;
  try {
    parsed = { secrets: parseEnv(form.secrets), spec: reformatData(form) };
  } catch (error) {
    // The field may be on an earlier step where its error is not shown, so name it
    const field = error instanceof FieldError ? error.field : 'secrets';
    return { error: `${field}: ${errorMessage(error)}` };
  }

  const res = await createApp({
    body: {
      name: form.name,
      secrets: parsed.secrets,
      spec: parsed.spec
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
