import z from 'zod';
import type { FormValue } from '@profidev/pleiades/components/form/types';
import type { AppSpec } from '#lib/client/index.ts';
import { DEFAULT, OFF, type SpecForm, fromForm, toForm } from './spec';

const dnsName = z
  .string()
  .min(1, 'Required')
  .max(63, 'At most 63 characters')
  .regex(
    /^[a-z0-9]([-a-z0-9]*[a-z0-9])?$/,
    'Lowercase letters, digits and dashes only'
  );

export const location = z.object({
  create_namespace: z.boolean().default(false),
  name: dnsName.default(''),
  namespace: dnsName.default('')
});

export const container = z.object({
  command: z.string().default(''),
  hosts: z.string().default(''),
  image: z.string().trim().min(1, 'Image is required').default(''),
  ports: z.string().default('http:80'),
  replicas: z.number().int().min(0).max(100).default(1)
});

export const config = z.object({
  env: z.string().default(''),
  external: z.string().default(''),
  generate: z.string().default(''),
  volumes: z.string().default('')
});

/** Selects hold their value as a list with one entry. */
const select = (value: string) => z.array(z.string()).default([value]);

export const integrations = z.object({
  advanced: z.string().default('{}'),
  database: select(OFF),
  egressPorts: z.string().default(''),
  forwardAuth: z.boolean().default(false),
  groups: z.array(z.string()).default([]),
  ingress: select(DEFAULT),
  network: select(OFF),
  oidc: select(OFF),
  oidcGroups: z.array(z.string()).default([]),
  storage: select(OFF),
  users: z.array(z.string()).default([])
});

export const secretValues = z.object({
  secrets: z.string().default('')
});

/** Everything the settings of an existing app edit. */
export const settings = container
  .extend(config.shape)
  .extend(integrations.shape);

export type SettingsForm = FormValue<typeof settings>;

const SELECTS = ['database', 'ingress', 'network', 'oidc', 'storage'] as const;

export const formatData = (spec: AppSpec): SettingsForm => {
  const form = toForm(spec);
  return {
    ...form,
    database: [form.database],
    ingress: [form.ingress],
    network: [form.network],
    oidc: [form.oidc],
    storage: [form.storage]
  };
};

/** Throws a FieldError for unparsable fields. */
export const reformatData = (form: SettingsForm): AppSpec => {
  const flat = { ...form } as unknown as SpecForm;
  for (const key of SELECTS) {
    flat[key] = form[key][0] ?? (key === 'ingress' ? DEFAULT : OFF);
  }
  return fromForm(flat);
};
