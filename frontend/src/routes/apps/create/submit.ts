import { createApp } from '#lib/client/index.ts';
import type { SettingsForm } from '../schema.svelte';
import { reformatData } from '../schema.svelte';
import { FieldError, parseEnv } from '../spec';

export type CreateForm = SettingsForm & {
  name: string;
  namespace: string;
  create_namespace: boolean;
  secrets: string;
};

/** Creates the app; returns the error to show or the path of the new app. */
export const submitCreate = async (
  form: CreateForm
): Promise<{ error: string } | { path: string }> => {
  let spec;
  let secrets;
  try {
    spec = reformatData(form);
    secrets = parseEnv(form.secrets);
  } catch (error) {
    // the field may be on an earlier step where its error is not shown, so name it
    const field = error instanceof FieldError ? error.field : 'secrets';
    return { error: `${field}: ${(error as Error).message}` };
  }

  const res = await createApp({
    body: {
      create_namespace: form.create_namespace,
      name: form.name,
      namespace: form.namespace,
      secrets,
      spec
    }
  });
  if (res.data) {
    return { path: `/apps/${res.data.namespace}/${res.data.name}` };
  }
  switch (res.response?.status) {
    case 409: {
      return {
        error: 'An app or namespace with this name already exists.'
      };
    }
    case 403: {
      return {
        error:
          'You can only use namespaces of your own apps, create a new one instead.'
      };
    }
    case 400: {
      return { error: `Invalid app: ${String(res.error)}` };
    }
    default: {
      return { error: 'Error creating app.' };
    }
  }
};
