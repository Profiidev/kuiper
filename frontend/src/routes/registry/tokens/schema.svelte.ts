import z from 'zod';
import type { AppRule, TokenInfo } from '#lib/client/index.ts';
import { dnsName } from '../../apps/schema.svelte';
import { endOfDay } from '../format';

/** The session storage key that hands a new token to its page. */
export const NEW_TOKEN_KEY = 'newAccessToken';

const appRule = z.object({
  // A single select, its value is a list
  app: z.array(dnsName).length(1, 'Select an app'),
  delete: z.boolean().default(false),
  pull: z.boolean().default(true),
  push: z.boolean().default(true),
  redeploy: z.boolean().default(true)
});

const rulesFields = {
  /** Limits the token to the apps of `rules`. */
  restricted: z.boolean().default(false),
  rules: z
    .array(appRule)
    .default([])
    .refine(
      (rules) => new Set(rules.map((r) => r.app[0])).size === rules.length,
      'An app may only have one rule'
    )
};

export const rulesSchema = z.object(rulesFields);

export const information = z.object({
  /** The last day the token works, empty for never. */
  expires: z
    .date()
    .optional()
    .refine(
      (value) => !value || endOfDay(value) > new Date(),
      'The expiry must be in the future'
    ),
  name: z.string().trim().min(1, 'Enter a name').max(100).default('')
});

/** Everything of a token: the create steps together and the detail page. */
export const tokenSettings = information.extend(rulesFields);

type TokenForm = z.infer<typeof tokenSettings>;

/** The body of a create or update request. */
export const reformatData = (form: TokenForm) => ({
  expires_at: form.expires && endOfDay(form.expires),
  name: form.name,
  rules: toRules(form)
});

export const formatData = (token: TokenInfo): TokenForm => ({
  expires: token.expires_at ?? undefined,
  name: token.name,
  ...fromRules(token.rules)
});

type RuleForm = z.infer<typeof appRule>;

export const newRule = (): RuleForm => ({
  app: [],
  delete: false,
  pull: true,
  push: true,
  redeploy: true
});

/** The rules for the API, none for an unrestricted token. */
export const toRules = (
  form: z.infer<typeof rulesSchema>
): AppRule[] | undefined =>
  form.restricted
    ? form.rules.map(({ app, ...actions }) => ({
        ...actions,
        app: app[0] ?? ''
      }))
    : undefined;

export const fromRules = (
  rules?: AppRule[] | null
): z.infer<typeof rulesSchema> => ({
  restricted: Boolean(rules),
  rules: (rules ?? []).map((r) => ({
    app: [r.app],
    delete: r.delete,
    pull: r.pull,
    push: r.push,
    redeploy: r.redeploy
  }))
});

/** A short summary of what a token may do, for the table. */
export const scope = (rules?: AppRule[] | null): string => {
  if (!rules) {
    return 'All apps';
  }
  if (!rules.length) {
    return 'Nothing';
  }
  return rules.map((r) => r.app).join(', ');
};
