import { computed } from 'vue'
import type { RouteLocationNormalizedLoaded } from 'vue-router'
import type { MessageKey } from '@/i18n/keys'
import { isWorkspaceId, WORKSPACES, type ScreenOwner, type WorkspaceId } from '@/workspaces/registry'
import { useAccountStatus } from './useAccountStatus'
import { useSetting, useSettings } from './useSettings'
import { useWorkspace } from './useWorkspace'
import { useAskTab } from './useDisplayChoices'
import { customizationPlatform } from './usePlatform'

export type NavDestinationId =
  | 'home'
  | 'learn'
  | 'live'
  | 'goals'
  | 'opportunities'
  | 'skills'
  | 'classrooms'
  | 'tutoring'
  | 'discussions'
  | 'community'
  | 'credentials'
  | 'notifications'
  | 'settings'
  | 'more'
  | 'instructor-dashboard'
  | 'instructor-courses'
  | 'instructor-inbox'
  | 'instructor-team'
  | 'instructor-workflows'
  | 'instructor-ai'
  | 'guardian-family'
  | 'guardian-children'
  | 'guardian-progress'
  | 'guardian-alerts'
  | 'interviews'

/** A phone tab: a screen, or the way into another workspace. */
export type NavTabId = NavDestinationId | `ws:${WorkspaceId}`

export interface NavDestination<Id extends NavTabId = NavDestinationId> {
  id: Id
  path: string
  labelKey: MessageKey
  mobileLabelKey?: MessageKey
  descKey: MessageKey
  /** Heroicons 24px outline path; empty string draws the concentric Goals target. */
  icon: string
  /** The one workspace this belongs to, or `core` when every workspace has it. */
  workspace: ScreenOwner
  /** Other workspaces whose menu may hold it; opening it there stays there. */
  alsoIn?: readonly WorkspaceId[]
  /** Destinations a phone hub already holds, so More leaves them out while the hub is in the bar. */
  contains?: readonly NavDestinationId[]
  /** Other sections this tab stands for, unless a tab of their own is in the bar. */
  alsoActiveOn?: readonly string[]
  alwaysLastOnMobile?: boolean
  supportsDesktopSidebar?: boolean
  supportsTopBarPin?: boolean
  supportsLanding?: boolean
}
export type NavTab = NavDestination<NavTabId>

export interface DesktopLayout {
  order: NavDestinationId[]
  hidden: NavDestinationId[]
  /** The skill graph at the foot of Learn's sidebar. */
  hideGraph: boolean
}

type PerWorkspace<T> = Partial<Record<WorkspaceId, T>>

export const MOBILE_TAB_MIN = 3
export const MOBILE_TAB_MAX = 5

/**
 * How many destination tabs (including More) fit beside the raised Ask tab,
 * which takes one of the bar's five places when chat opens from the tab bar.
 */
export function mobileTabMax(askTab: boolean): number {
  return askTab ? MOBILE_TAB_MAX - 1 : MOBILE_TAB_MAX
}

/**
 * Whether a workspace's phone tab bar carries the raised Ask tab when
 * `ui.chat_entry` chooses it. Only Learn's does; the others keep all five
 * places, and their chat opens from the floating button instead.
 */
export function hasAskTab(ws: WorkspaceId, askTabChosen: boolean): boolean {
  return askTabChosen && ws === 'learn'
}
export const TOPBAR_PIN_MAX = 4

export const NAV_DESTINATIONS: readonly NavDestination[] = [
  {
    id: 'home',
    path: '/home',
    labelKey: 'nav.primary.home',
    descKey: 'nav.more.homeDesc',
    icon: 'M3 12l2-2m0 0l7-7 7 7M5 10v10a1 1 0 001 1h3m10-11l2 2m-2-2v10a1 1 0 01-1 1h-3m-6 0a1 1 0 001-1v-4a1 1 0 011-1h2a1 1 0 011 1v4a1 1 0 001 1m-6 0h6',
    workspace: 'learn',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  // Learn's two hubs, each with its sections under `?tab=`.
  {
    id: 'learn',
    path: '/learn',
    labelKey: 'nav.primary.courses',
    descKey: 'nav.more.learnDesc',
    icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
    workspace: 'learn',
    alsoActiveOn: ['/courses', '/learning'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'live',
    path: '/live',
    labelKey: 'nav.primary.live',
    descKey: 'nav.more.liveDesc',
    icon: 'M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z',
    workspace: 'learn',
    contains: ['classrooms', 'tutoring'],
    alsoActiveOn: ['/classrooms', '/tutoring'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'goals',
    path: '/goals',
    alsoActiveOn: ['/skills'],
    labelKey: 'nav.primary.goals',
    descKey: 'nav.more.goalsDesc',
    icon: '',
    workspace: 'learn',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'opportunities',
    path: '/opportunities',
    labelKey: 'nav.primary.opportunities',
    descKey: 'nav.more.opportunitiesDesc',
    icon: 'M20.25 14.15v4.25c0 1.094-.787 2.036-1.872 2.18-2.087.277-4.216.42-6.378.42s-4.291-.143-6.378-.42c-1.085-.144-1.872-1.086-1.872-2.18v-4.25m16.5 0a2.18 2.18 0 00.75-1.661V8.706c0-1.081-.768-2.015-1.837-2.175a48.114 48.114 0 00-3.413-.387m4.5 8.006c-.194.165-.42.295-.673.38A23.978 23.978 0 0112 15.75c-2.648 0-5.195-.429-7.577-1.22a2.016 2.016 0 01-.673-.38m0 0A2.18 2.18 0 013 12.489V8.706c0-1.081.768-2.015 1.837-2.175a48.111 48.111 0 013.413-.387m7.5 0V5.25A2.25 2.25 0 0013.5 3h-3a2.25 2.25 0 00-2.25 2.25v.894m7.5 0a48.667 48.667 0 00-7.5 0',
    workspace: 'learn',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'skills',
    path: '/skills',
    labelKey: 'nav.primary.skills',
    descKey: 'nav.more.skillsDesc',
    icon: 'M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z',
    workspace: 'learn',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'classrooms',
    path: '/classrooms',
    labelKey: 'nav.sections.classrooms',
    mobileLabelKey: 'nav.primary.classes',
    descKey: 'nav.more.classroomsDesc',
    icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
    workspace: 'learn',
    alsoIn: ['teach'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'tutoring',
    path: '/tutoring',
    labelKey: 'nav.sections.liveTutoring',
    mobileLabelKey: 'nav.primary.tutoring',
    descKey: 'nav.more.tutoringDesc',
    icon: 'M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z',
    workspace: 'learn',
    alsoIn: ['teach'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'discussions',
    path: '/discussions',
    labelKey: 'nav.primary.opinions',
    descKey: 'nav.more.discussionsDesc',
    icon: 'M7 8h10M7 12h4m1 8l-4-4H5a2 2 0 01-2-2V6a2 2 0 012-2h14a2 2 0 012 2v8a2 2 0 01-2 2h-3l-4 4z',
    workspace: 'learn',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'community',
    path: '/community',
    labelKey: 'nav.primary.community',
    descKey: 'nav.more.communityDesc',
    icon: 'M3 6l3 1m0 0l-3 9a5.002 5.002 0 006.001 0M6 7l3 9M6 7l6-2m6 2l3-1m-3 1l-3 9a5.002 5.002 0 006.001 0M18 7l3 9m-3-9l-6-2m0-2v2m0 16V5m0 16H9m3 0h3',
    workspace: 'learn',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'credentials',
    path: '/skills?tab=credentials',
    alsoActiveOn: ['/credentials'],
    labelKey: 'nav.primary.credentials',
    descKey: 'nav.more.credentialsDesc',
    icon: 'M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z',
    workspace: 'learn',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'notifications',
    path: '/notifications',
    labelKey: 'notifications.title',
    descKey: 'nav.more.notificationsDesc',
    icon: 'M15 17h5l-1.405-1.405A2.032 2.032 0 0118 14.158V11a6.002 6.002 0 00-4-5.659V5a2 2 0 10-4 0v.341C7.67 6.165 6 8.388 6 11v3.159c0 .538-.214 1.055-.595 1.436L4 17h5m6 0v1a3 3 0 11-6 0v-1m6 0H9',
    workspace: 'core',
    supportsDesktopSidebar: false,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
  {
    id: 'settings',
    path: '/settings',
    labelKey: 'settings.nav.heading',
    descKey: 'nav.more.settingsDesc',
    icon: 'M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.065 2.572c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.572 1.065c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.065-2.572c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z',
    workspace: 'core',
    supportsDesktopSidebar: false,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
  // Teach
  {
    id: 'instructor-dashboard',
    path: '/instructor',
    labelKey: 'nav.primary.dashboard',
    descKey: 'nav.more.instructorDashboardDesc',
    icon: 'M3 13.125C3 12.504 3.504 12 4.125 12h2.25c.621 0 1.125.504 1.125 1.125v6.75C7.5 20.496 6.996 21 6.375 21h-2.25A1.125 1.125 0 013 19.875v-6.75zM9.75 8.625c0-.621.504-1.125 1.125-1.125h2.25c.621 0 1.125.504 1.125 1.125v11.25c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V8.625zM16.5 4.125c0-.621.504-1.125 1.125-1.125h2.25C20.496 3 21 3.504 21 4.125v15.75c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V4.125z',
    workspace: 'teach',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'instructor-courses',
    path: '/instructor/courses',
    labelKey: 'nav.primary.myCourses',
    mobileLabelKey: 'nav.primary.courses',
    descKey: 'nav.more.instructorCoursesDesc',
    icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
    workspace: 'teach',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'instructor-inbox',
    path: '/instructor/inbox',
    labelKey: 'nav.primary.inbox',
    descKey: 'nav.more.instructorInboxDesc',
    icon: 'M2.25 13.5h3.86a2.25 2.25 0 012.012 1.244l.256.512a2.25 2.25 0 002.013 1.244h3.218a2.25 2.25 0 002.013-1.244l.256-.512a2.25 2.25 0 012.013-1.244h3.859m-19.5.338V18a2.25 2.25 0 002.25 2.25h15A2.25 2.25 0 0021.75 18v-4.162c0-.224-.034-.447-.1-.661L19.24 5.338a2.25 2.25 0 00-2.15-1.588H6.911a2.25 2.25 0 00-2.15 1.588L2.35 13.177a2.25 2.25 0 00-.1.661z',
    workspace: 'teach',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'interviews',
    path: '/interviews',
    labelKey: 'nav.primary.interviews',
    descKey: 'nav.more.interviewsDesc',
    icon: 'M8.25 6.75h7.5M8.25 10.5h7.5M8.25 14.25h4.5M6 21h12a2.25 2.25 0 002.25-2.25V5.25A2.25 2.25 0 0018 3H6a2.25 2.25 0 00-2.25 2.25v13.5A2.25 2.25 0 006 21z',
    workspace: 'hiring',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'instructor-team',
    path: '/instructor/team',
    labelKey: 'instructor.workspace.team',
    descKey: 'nav.more.instructorTeamDesc',
    icon: 'M4 20a6 6 0 0112 0M14 7a4 4 0 11-8 0 4 4 0 018 0zM20 20a6 6 0 00-3-5',
    workspace: 'teach',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  {
    id: 'instructor-workflows',
    path: '/instructor/workflows',
    labelKey: 'instructor.studio.workflows',
    descKey: 'nav.more.instructorWorkflowsDesc',
    icon: 'M4 4h6v6H4zM14 14h6v6h-6zM14 7h3v7M7 10v7h7',
    workspace: 'teach',
    supportsDesktopSidebar: true,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
  {
    id: 'instructor-ai',
    path: '/instructor/ai',
    labelKey: 'instructor.studio.aiSettings',
    descKey: 'nav.more.instructorAiDesc',
    icon: 'M4 7h16M4 17h16M8 4v6M16 14v6',
    workspace: 'teach',
    supportsDesktopSidebar: true,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
  // Family
  {
    id: 'guardian-family',
    path: '/guardian?tab=planner',
    labelKey: 'guardian.notebook.planner',
    mobileLabelKey: 'nav.primary.planner',
    descKey: 'nav.more.guardianFamilyDesc',
    icon: 'M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z',
    workspace: 'family',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  {
    id: 'guardian-children',
    path: '/guardian?tab=notebooks',
    labelKey: 'nav.primary.children',
    descKey: 'nav.more.guardianChildrenDesc',
    icon: 'M15 19.128a9.38 9.38 0 002.625.372 9.337 9.337 0 004.121-.952 4.125 4.125 0 00-7.533-2.493M15 19.128v-.003c0-1.113-.285-2.16-.786-3.07M15 19.128v.106A12.318 12.318 0 018.624 21c-2.331 0-4.512-.645-6.374-1.766l-.001-.109a6.375 6.375 0 0111.964-3.07M12 6.375a3.375 3.375 0 11-6.75 0 3.375 3.375 0 016.75 0zm8.25 2.25a2.625 2.625 0 11-5.25 0 2.625 2.625 0 015.25 0z',
    workspace: 'family',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'guardian-progress',
    path: '/guardian?tab=progress',
    labelKey: 'nav.primary.progress',
    descKey: 'nav.more.guardianProgressDesc',
    icon: 'M3 13.125C3 12.504 3.504 12 4.125 12h2.25c.621 0 1.125.504 1.125 1.125v6.75C7.5 20.496 6.996 21 6.375 21h-2.25A1.125 1.125 0 013 19.875v-6.75zM9.75 8.625c0-.621.504-1.125 1.125-1.125h2.25c.621 0 1.125.504 1.125 1.125v11.25c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V8.625zM16.5 4.125c0-.621.504-1.125 1.125-1.125h2.25C20.496 3 21 3.504 21 4.125v15.75c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V4.125z',
    workspace: 'family',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  {
    id: 'guardian-alerts',
    path: '/guardian?tab=alerts',
    labelKey: 'nav.primary.alerts',
    descKey: 'nav.more.guardianAlertsDesc',
    icon: 'M15 17h5l-1.405-1.405A2.032 2.032 0 0118 14.158V11a6.002 6.002 0 00-4-5.659V5a2 2 0 10-4 0v.341C7.67 6.165 6 8.388 6 11v3.159c0 .538-.214 1.055-.595 1.436L4 17h5m6 0v1a3 3 0 11-6 0v-1m6 0H9',
    workspace: 'family',
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  // More hub — always last in mobile bottom bar
  {
    id: 'more',
    path: '/more',
    labelKey: 'nav.primary.more',
    descKey: 'nav.more.subtitle',
    icon: 'M4 6h16M4 12h16M4 18h16',
    workspace: 'core',
    alwaysLastOnMobile: true,
    supportsDesktopSidebar: false,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
] as const

const DESTINATION_MAP = new Map<NavDestinationId, NavDestination>(
  NAV_DESTINATIONS.map((d) => [d.id, d]),
)

const isPresent = <T>(value: T | undefined): value is T => value !== undefined

export function getDestination(id: NavDestinationId): NavDestination | undefined {
  return DESTINATION_MAP.get(id)
}

/** Whether a workspace's menu, tabs and pins may hold this destination. */
export function belongsTo(dest: NavDestination, ws: WorkspaceId): boolean {
  if (dest.id === 'opportunities' && !useAccountStatus().openingsAvailable.value) return false
  return dest.workspace === 'core' || dest.workspace === ws || Boolean(dest.alsoIn?.includes(ws))
}

export function destinationsFor(ws: WorkspaceId): NavDestination[] {
  return NAV_DESTINATIONS.filter((d) => belongsTo(d, ws))
}

/** The workspace another workspace's tab leads to. */
export function tabWorkspace(id: NavTabId): WorkspaceId | null {
  const ws = id.startsWith('ws:') ? id.slice(3) : null
  return isWorkspaceId(ws) ? ws : null
}

export interface TabContext {
  askTab?: boolean
  /** Workspaces added on this device, first added first. */
  extras?: readonly WorkspaceId[]
}

export function defaultMobileTabs(ws: WorkspaceId, { askTab = false, extras = [] }: TabContext = {}): NavTabId[] {
  if (ws !== 'learn') return ['ws:learn', ...WORKSPACES[ws].tabs, 'more']
  // With the Ask tab in the middle, Goals moves under More. The first
  // workspace added takes Live's place.
  const first = extras[0]
  return [
    ...WORKSPACES.learn.tabs
      .filter((id) => id !== 'goals' || !hasAskTab(ws, askTab))
      .map((id): NavTabId => id === 'live' && first ? `ws:${first}` : id),
    'more',
  ]
}

/** Whether a workspace's phone tab bar may hold this tab. */
function mayHoldTab(id: NavTabId, ws: WorkspaceId, extras: readonly WorkspaceId[]): boolean {
  const target = tabWorkspace(id)
  if (target) return target !== ws && (target === 'learn' || extras.includes(target))
  const dest = DESTINATION_MAP.get(id as NavDestinationId)
  return Boolean(dest && belongsTo(dest, ws))
}

/**
 * Enforce the phone tab bar's rules:
 * - Only tabs this workspace may hold.
 * - `more` is always last. Outside Learn, Learn is always first: it is the way back.
 * - Three to five tabs, counting both.
 */
export function normalizeMobileTabs(
  candidate: readonly NavTabId[] | undefined,
  ws: WorkspaceId,
  context: TabContext = {},
): NavTabId[] {
  const defaults = defaultMobileTabs(ws, context)
  const max = mobileTabMax(hasAskTab(ws, context.askTab ?? false))
  const raw = Array.isArray(candidate) && candidate.length > 0 ? candidate : defaults

  const picked: NavTabId[] = ws === 'learn' ? [] : ['ws:learn']
  const take = (ids: readonly NavTabId[], limit: number) => {
    for (const id of ids) {
      if (picked.length >= limit) return
      if (id === 'more' || picked.includes(id) || !mayHoldTab(id, ws, context.extras ?? [])) continue
      picked.push(id)
    }
  }
  take(raw, max - 1)
  take(defaults, MOBILE_TAB_MIN - 1)
  return [...picked, 'more']
}

export function normalizeDesktopLayout(
  raw: Partial<DesktopLayout> | undefined,
  ws: WorkspaceId,
): DesktopLayout {
  const menu = WORKSPACES[ws].menu
  // Screens outside the default menu start hidden, and can be pinned into it.
  const optional = destinationsFor(ws)
    .filter((d) => d.supportsDesktopSidebar && !menu.includes(d.id))
    .map((d) => d.id)
  const all = [...menu, ...optional]
  const known = (ids: readonly NavDestinationId[] | undefined) =>
    [...new Set((ids ?? []).filter((id) => all.includes(id)))]

  const chosen = known(raw?.order)
  return {
    order: [...chosen, ...all.filter((id) => !chosen.includes(id))],
    hidden: known([...(raw?.hidden ?? []), ...optional.filter((id) => !chosen.includes(id))]),
    hideGraph: raw?.hideGraph === true,
  }
}

export function normalizeTopBarPinned(raw: unknown, ws: WorkspaceId): NavDestinationId[] {
  if (!Array.isArray(raw)) return []
  return [...new Set<unknown>(raw)]
    .map((id) => DESTINATION_MAP.get(id as NavDestinationId))
    .filter((d): d is NavDestination => Boolean(d?.supportsTopBarPin && belongsTo(d, ws)))
    .slice(0, TOPBAR_PIN_MAX)
    .map((d) => d.id)
}

export const startPagesFor = (ws: WorkspaceId) =>
  destinationsFor(ws).filter((d) => d.supportsLanding)

export const isStartPage = (path: string, ws: WorkspaceId) =>
  startPagesFor(ws).some((d) => d.path === path)

/**
 * Whether `dest` is where the person is. `peers` are the entries beside it: a
 * hub stands for the sections it holds unless one has an entry of its own.
 */
export function isDestinationActive(
  dest: NavTab,
  route: Pick<RouteLocationNormalizedLoaded, 'path' | 'query'>,
  peers: readonly NavTab[],
  familyStart: 'planner' | 'notebooks' = 'notebooks',
): boolean {
  if (tabWorkspace(dest.id)) return false
  const under = (path: string) => route.path === path || route.path.startsWith(`${path}/`)
  const [base = dest.path, query] = dest.path.split('?')
  const tab = query ? new URLSearchParams(query).get('tab') : null
  if (base === '/guardian') {
    if (route.path === base) return (route.query.tab || familyStart) === tab
    return dest.id === 'guardian-children' && under('/guardian/child')
  }
  const held = dest.alsoActiveOn?.find(under)
  if (held) return !peers.some((peer) => peer.path === held)
  if (tab) return route.path === base && route.query.tab === tab
  if (base === '/home' || base === '/instructor') return route.path === base
  if (dest.id === 'instructor-inbox' && under('/instructor/review')) return true
  // Another entry for one tab of this page takes over while that tab is open.
  if (peers.some((peer) => peer !== dest && peer.path === `${base}?tab=${String(route.query.tab)}`)) return false
  return under(base)
}

export function useNavigationLayout() {
  const { current, added, extras, open } = useWorkspace()

  const mobileTabsSetting = useSetting<PerWorkspace<NavTabId[]>>('nav.mobile_tabs')
  const desktopLayoutSetting = useSetting<PerWorkspace<Partial<DesktopLayout>>>('nav.desktop_layout')
  const topBarPinnedSetting = useSetting<PerWorkspace<NavDestinationId[]>>('nav.topbar_pinned')
  const startKey = `nav.start_pages_${customizationPlatform()}` as const
  const startPagesSetting = useSetting<PerWorkspace<string>>(startKey)
  const askTabChosen = useAskTab()

  const askTab = computed(() => hasAskTab(current.value, askTabChosen.value))
  const tabContext = computed<TabContext>(() => ({ askTab: askTabChosen.value, extras: extras.value }))

  const getMobileTabs = (ws: WorkspaceId) =>
    normalizeMobileTabs(mobileTabsSetting.ref.value?.[ws], ws, tabContext.value)
  const getDesktopLayout = (ws: WorkspaceId) =>
    normalizeDesktopLayout(desktopLayoutSetting.ref.value?.[ws], ws)
  const getTopBarPinned = (ws: WorkspaceId) =>
    normalizeTopBarPinned(topBarPinnedSetting.ref.value?.[ws], ws)
  /** The start page chosen for a workspace, or `auto` for its own. */
  function getStartPage(ws: WorkspaceId): string {
    const path = startPagesSetting.ref.value?.[ws]
    return path && isStartPage(path, ws) ? path : 'auto'
  }
  function startPath(ws: WorkspaceId): string {
    const path = getStartPage(ws)
    return path === 'auto' ? WORKSPACES[ws].start : path
  }

  function getTab(id: NavTabId): NavTab | undefined {
    const ws = tabWorkspace(id)
    if (!ws) return DESTINATION_MAP.get(id as NavDestinationId)
    const { nameKey, descKey, icon } = WORKSPACES[ws]
    return { id, path: startPath(ws), labelKey: nameKey, descKey, icon, workspace: 'core' }
  }

  const mobileTabIds = computed(() => getMobileTabs(current.value))
  const mobileTabs = computed(() => mobileTabIds.value.map(getTab).filter(isPresent))

  /** Destinations of this workspace that the phone tab bar does not reach, directly or through a hub. */
  const moreDestinations = computed(() => {
    const reached = new Set<NavTabId>(mobileTabs.value.flatMap((tab) => [tab.id, ...tab.contains ?? []]))
    return destinationsFor(current.value).filter((d) => d.id !== 'more' && !reached.has(d.id))
  })

  function menuFor(ws: WorkspaceId): NavDestination[] {
    const { order, hidden } = getDesktopLayout(ws)
    return order.filter((id) => !hidden.includes(id)).map(getDestination).filter(isPresent)
  }

  const desktopLayout = computed(() => getDesktopLayout(current.value))
  /** Default menu entries the person hid, which More still reaches. */
  const hasHiddenMenu = computed(() =>
    WORKSPACES[current.value].menu.some((id) => desktopLayout.value.hidden.includes(id)))
  const topBarPinned = computed(() =>
    getTopBarPinned(current.value).map(getDestination).filter(isPresent))

  /** Write one workspace's part of a layout setting; `undefined` puts its defaults back. */
  async function save<T>(
    key: string,
    setting: ReturnType<typeof useSetting<PerWorkspace<T>>>,
    ws: WorkspaceId,
    value: T | undefined,
  ) {
    if (!useSettings().byKey.value.has(key)) throw new Error(`Setting unavailable: ${key}`)
    const next = { ...setting.ref.value }
    if (value === undefined) delete next[ws]
    else next[ws] = value
    if (Object.keys(next).length) await setting.set(next)
    else await setting.reset()
  }

  const saveMobileTabs = (ws: WorkspaceId, ids?: NavTabId[]) =>
    save('nav.mobile_tabs', mobileTabsSetting, ws, ids && normalizeMobileTabs(ids, ws, tabContext.value))
  const saveDesktopLayout = (ws: WorkspaceId, layout?: DesktopLayout) =>
    save('nav.desktop_layout', desktopLayoutSetting, ws, layout && normalizeDesktopLayout(layout, ws))
  const saveTopBarPinned = (ws: WorkspaceId, ids?: NavDestinationId[]) =>
    save('nav.topbar_pinned', topBarPinnedSetting, ws, ids && normalizeTopBarPinned(ids, ws))
  const saveStartPage = (ws: WorkspaceId, path: string) =>
    save(startKey, startPagesSetting, ws, isStartPage(path, ws) ? path : undefined)

  return {
    current,
    added,
    extras,
    open,
    /** The raised Ask tab holds the middle of this workspace's phone tab bar. */
    askTab,
    /** `ui.chat_entry` chooses the Ask tab (which only Learn's bar shows). */
    askTabChosen,
    tabContext,
    mobileTabIds,
    mobileTabs,
    moreDestinations,
    menuFor,
    desktopLayout,
    hasHiddenMenu,
    topBarPinned,
    startPath,
    getTab,
    getMobileTabs,
    getDesktopLayout,
    getTopBarPinned,
    getStartPage,
    saveMobileTabs,
    saveDesktopLayout,
    saveTopBarPinned,
    saveStartPage,
  }
}
