import Settings from '@lucide/svelte/icons/settings';
import House from '@lucide/svelte/icons/house';
import { Permission } from '#lib/permissions.svelte.ts';
import Users from '@lucide/svelte/icons/users';
import User from '@lucide/svelte/icons/user';
import Boxes from '@lucide/svelte/icons/boxes';
import Plug from '@lucide/svelte/icons/plug';
import Container from '@lucide/svelte/icons/container';
import KeyRound from '@lucide/svelte/icons/key-round';
import type { NavGroup } from '@profidev/pleiades/components/nav/sidebar/types';

export const items: NavGroup[] = [
  {
    items: [{ href: '/', icon: House, label: 'Overview' }],
    label: 'Overview'
  },
  {
    items: [
      { href: '/apps', icon: Boxes, label: 'Apps' },
      {
        href: '/providers',
        icon: Plug,
        label: 'Providers',
        requiredPermission: Permission.PROVIDER_VIEW
      }
    ],
    label: 'Apps'
  },
  {
    items: [
      { href: '/registry/images', icon: Container, label: 'Images' },
      { href: '/registry/tokens', icon: KeyRound, label: 'Access Tokens' }
    ],
    label: 'Registry'
  },
  {
    items: [
      {
        href: '/users',
        icon: User,
        label: 'Users',
        requiredPermission: Permission.USER_VIEW
      },
      {
        href: '/groups',
        icon: Users,
        label: 'Groups',
        requiredPermission: Permission.GROUP_VIEW
      },
      {
        href: '/settings',
        icon: Settings,
        label: 'Settings',
        requiredPermission: Permission.SETTINGS_VIEW
      }
    ],
    label: 'Administration'
  }
];

export const noAuthPaths = [
  '/login',
  '/setup',
  '/password',
  '/password/forgot',
  '/password/reset'
];

export const noSidebarPaths = [...noAuthPaths, '/auth/cli'];
