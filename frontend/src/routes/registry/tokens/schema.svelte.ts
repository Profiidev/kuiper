import z from 'zod';

export const createTokenSchema = z.object({
  /** `YYYY-MM-DD` of the last day the token works, empty for never. */
  expires: z
    .string()
    .default('')
    .refine(
      (value) => !value || new Date(`${value}T23:59:59`) > new Date(),
      'The expiry must be in the future'
    ),
  name: z.string().trim().min(1, 'Enter a name').max(100).default('')
});
