import { defineParams } from '@sveltejs/kit/params';

/** Tabs of the app detail page, the overview has no segment. */
const TABS = new Set(['settings', 'logs', 'deploys', 'images', 'webhook']);
/** Sections of the app settings tab, the app section has no segment. */
export const SECTIONS = new Set([
  'routing',
  'config',
  'secrets',
  'storage',
  'data',
  'login',
  'access',
  'advanced'
]);

export const params = defineParams({
  section: (param: string) => (SECTIONS.has(param) ? param : undefined),
  tab: (param: string) => (TABS.has(param) ? param : undefined)
});
