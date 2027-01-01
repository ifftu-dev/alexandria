import type { MessageKey } from '@/i18n/keys'
import type { AccentColor } from '@/composables/useAppearance'
import type { NavDestinationId } from '@/composables/useNavigationLayout'

/**
 * The workspaces built into the app. A workspace is a view: it changes the
 * menu, the colour and what is offered, and never grants a right (ADR 0011).
 */
export const WORKSPACE_IDS = ['learn', 'teach', 'family', 'hiring'] as const
export type WorkspaceId = (typeof WORKSPACE_IDS)[number]

/** Who a screen belongs to. `core` screens (settings, profile, search) keep the current workspace. */
export type ScreenOwner = WorkspaceId | 'core'

export interface Workspace {
  id: WorkspaceId
  nameKey: MessageKey
  descKey: MessageKey
  /** Heroicons 24px outline path. */
  icon: string
  /** Starting highlight. Learn has none: it uses the person's own (`ui.accent`). */
  accent: AccentColor | null
  /** Role its commands still read, set when the workspace is added and left when it is removed. */
  role?: 'instructor' | 'parent'
  menu: readonly NavDestinationId[]
  /** Phone tabs between Learn's own tab, which comes first outside Learn, and More. */
  tabs: readonly NavDestinationId[]
  start: string
}

export const WORKSPACES: Readonly<Record<WorkspaceId, Workspace>> = {
  learn: {
    id: 'learn',
    nameKey: 'workspaces.learn.name',
    descKey: 'workspaces.learn.desc',
    icon: 'M12 4.5 2.5 9 12 13.5 21.5 9 12 4.5zM6 11v4.5c0 1.4 2.7 2.8 6 2.8s6-1.4 6-2.8V11M21.5 9v5.5',
    accent: null,
    menu: ['home', 'learn', 'live', 'goals', 'skills', 'discussions', 'credentials'],
    tabs: ['home', 'learn', 'goals', 'live'],
    start: '/home',
  },
  teach: {
    id: 'teach',
    nameKey: 'workspaces.teach.name',
    descKey: 'workspaces.teach.desc',
    icon: 'M4 5h16v10H4zM8 19h8M12 15v4M8 9h5M8 12h3',
    accent: 'amber',
    role: 'instructor',
    menu: [
      'instructor-dashboard', 'instructor-courses', 'instructor-inbox', 'classrooms', 'tutoring',
      'instructor-team', 'instructor-workflows', 'instructor-ai',
    ],
    tabs: ['instructor-dashboard', 'instructor-courses', 'instructor-inbox'],
    start: '/instructor/courses',
  },
  family: {
    id: 'family',
    nameKey: 'workspaces.family.name',
    descKey: 'workspaces.family.desc',
    icon: 'M9 10a3 3 0 100-6 3 3 0 000 6zM3.5 20v-2A4.5 4.5 0 018 13.5h2a4.5 4.5 0 014.5 4.5v2M17 14a2 2 0 100-4 2 2 0 000 4zM17 16.5c2 0 3.5 1.3 3.5 3.5',
    accent: 'teal',
    role: 'parent',
    menu: ['guardian-children', 'guardian-family', 'guardian-progress', 'guardian-alerts'],
    tabs: ['guardian-children', 'guardian-family', 'guardian-alerts'],
    // No `?tab=`, so the page opens on the start screen chosen for families.
    start: '/guardian',
  },
  hiring: {
    id: 'hiring',
    nameKey: 'workspaces.hiring.name',
    descKey: 'workspaces.hiring.desc',
    icon: 'M20 7h-4V5a2 2 0 00-2-2h-4a2 2 0 00-2 2v2H4a1 1 0 00-1 1v11a1 1 0 001 1h16a1 1 0 001-1V8a1 1 0 00-1-1zM10 7V5h4v2M3 12h18',
    accent: 'sky',
    menu: ['interviews'],
    tabs: ['interviews'],
    start: '/interviews',
  },
}

export const ADD_WORKSPACE_ICON = 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM16.5 13v7M13 16.5h7'

export const isWorkspaceId = (id: unknown): id is WorkspaceId =>
  (WORKSPACE_IDS as readonly unknown[]).includes(id)
