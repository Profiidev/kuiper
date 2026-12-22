import { defineParams } from '@sveltejs/kit/params';

/** Tabs of the app detail page, the overview has no segment. */
const TABS = new Set(['settings', 'secrets', 'logs', 'deploys', 'webhook']);

export const params = defineParams({
  tab: (param: string) => (TABS.has(param) ? param : undefined)
});
