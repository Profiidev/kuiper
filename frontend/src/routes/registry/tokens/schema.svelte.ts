import z from 'zod';
import { endOfDay } from '../format';

export const createTokenSchema = z.object({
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
