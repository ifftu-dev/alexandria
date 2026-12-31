import { computed } from 'vue'
import type { MessageKey } from '@/i18n/keys'
import { useSetting, useSettings } from './useSettings'
import { useMode } from './useMode'
import { useAccountStatus } from './useAccountStatus'
import { useAskTab } from './useDisplayChoices'
import { customizationPlatform } from './usePlatform'

export type NavSurfaceRole = 'learner' | 'instructor' | 'guardian'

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
  | 'courses'
  | 'credentials'
  | 'notifications'
  | 'settings'
  | 'more'
  | 'instructor-dashboard'
  | 'instructor-courses'
  | 'instructor-inbox'
  | 'instructor-interviews'
  | 'instructor-team'
  | 'instructor-workflows'
  | 'instructor-ai'
  | 'guardian-family'
  | 'guardian-children'
  | 'guardian-progress'
  | 'guardian-alerts'

export type DesktopSectionId = 'tutoring' | 'classrooms' | 'skill_graph'

export interface NavDestination {
  id: NavDestinationId
  path: string
  labelKey: MessageKey
  mobileLabelKey?: MessageKey
  descKey: MessageKey
  /** Heroicons 24px outline path; empty string draws the concentric Goals target. */
  icon: string
  roles: NavSurfaceRole[]
  requiresInstructor?: boolean
  /** Destinations a phone hub already holds, so More leaves them out while the hub is in the bar. */
  contains?: readonly NavDestinationId[]
  /** Other sections this tab stands for, unless a tab of their own is in the bar. */
  alsoActiveOn?: readonly string[]
  alwaysLastOnMobile?: boolean
  supportsDesktopSidebar?: boolean
  supportsTopBarPin?: boolean
  supportsLanding?: boolean
}

export interface DesktopRoleLayout {
  order: NavDestinationId[]
  hidden: NavDestinationId[]
  sections: DesktopSectionId[]
  hiddenSections: DesktopSectionId[]
}

export type MobileTabsConfig = Partial<Record<NavSurfaceRole, NavDestinationId[]>>
export type DesktopLayoutConfig = Partial<Record<NavSurfaceRole, Partial<DesktopRoleLayout>>>
export type TopBarPinnedConfig =
  | NavDestinationId[]
  | Partial<Record<NavSurfaceRole, NavDestinationId[]>>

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
 * Whether `role`'s phone tab bar carries the raised Ask tab when `ui.chat_entry`
 * chooses it. Only the learner bar does; instructor and guardian bars keep all
 * five places, and their chat opens from the floating button instead.
 */
export function hasAskTab(role: NavSurfaceRole, askTabChosen: boolean): boolean {
  return askTabChosen && role === 'learner'
}
export const TOPBAR_PIN_MAX = 4

export const DEFAULT_DESKTOP_SECTIONS: DesktopSectionId[] = ['tutoring', 'classrooms', 'skill_graph']

export const NAV_DESTINATIONS: readonly NavDestination[] = [
  {
    id: 'home',
    path: '/home',
    labelKey: 'nav.primary.home',
    descKey: 'nav.more.homeDesc',
    icon: 'M3 12l2-2m0 0l7-7 7 7M5 10v10a1 1 0 001 1h3m10-11l2 2m-2-2v10a1 1 0 01-1 1h-3m-6 0a1 1 0 001-1v-4a1 1 0 011-1h2a1 1 0 011 1v4a1 1 0 001 1m-6 0h6',
    roles: ['learner', 'guardian'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  // The learner's phone hubs. Desktop keeps the separate destinations they hold.
  {
    id: 'learn',
    path: '/learn',
    labelKey: 'nav.primary.learn',
    descKey: 'nav.more.learnDesc',
    icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
    roles: ['learner'],
    contains: ['courses'],
    alsoActiveOn: ['/courses', '/learning'],
  },
  {
    id: 'live',
    path: '/live',
    labelKey: 'nav.primary.live',
    descKey: 'nav.more.liveDesc',
    icon: 'M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z',
    roles: ['learner'],
    contains: ['classrooms', 'tutoring'],
    alsoActiveOn: ['/classrooms', '/tutoring'],
  },
  {
    id: 'goals',
    path: '/goals',
    alsoActiveOn: ['/skills'],
    labelKey: 'nav.primary.goals',
    descKey: 'nav.more.goalsDesc',
    icon: '',
    roles: ['learner', 'guardian'],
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
    roles: ['learner'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'skills',
    path: '/skills',
    labelKey: 'nav.primary.skillsAndCredentials',
    mobileLabelKey: 'nav.primary.skills',
    descKey: 'nav.more.skillsDesc',
    icon: 'M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z',
    roles: ['learner', 'instructor', 'guardian'],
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
    roles: ['learner', 'instructor', 'guardian'],
    supportsDesktopSidebar: false,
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
    roles: ['learner', 'instructor', 'guardian'],
    supportsDesktopSidebar: false,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'discussions',
    path: '/discussions',
    labelKey: 'nav.primary.opinions',
    descKey: 'nav.more.discussionsDesc',
    icon: 'M7 8h10M7 12h4m1 8l-4-4H5a2 2 0 01-2-2V6a2 2 0 012-2h14a2 2 0 012 2v8a2 2 0 01-2 2h-3l-4 4z',
    roles: ['learner', 'instructor', 'guardian'],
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
    roles: ['learner', 'instructor', 'guardian'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'courses',
    path: '/courses',
    labelKey: 'courses.index.title',
    descKey: 'nav.more.coursesDesc',
    icon: 'M12 6.042A8.967 8.967 0 006 3.75c-1.052 0-2.062.18-3 .512v14.25A8.987 8.987 0 016 18c2.305 0 4.408.867 6 2.292m0-14.25a8.966 8.966 0 016-2.292c1.052 0 2.062.18 3 .512v14.25A8.987 8.987 0 0018 18a8.967 8.967 0 00-6 2.292m0-14.25v14.25',
    roles: ['learner', 'guardian'],
    supportsDesktopSidebar: false,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'credentials',
    path: '/dashboard/credentials',
    labelKey: 'credentials.page.title',
    descKey: 'nav.more.credentialsDesc',
    icon: 'M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z',
    roles: ['learner', 'instructor', 'guardian'],
    supportsDesktopSidebar: false,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  {
    id: 'notifications',
    path: '/notifications',
    labelKey: 'notifications.title',
    descKey: 'nav.more.notificationsDesc',
    icon: 'M15 17h5l-1.405-1.405A2.032 2.032 0 0118 14.158V11a6.002 6.002 0 00-4-5.659V5a2 2 0 10-4 0v.341C7.67 6.165 6 8.388 6 11v3.159c0 .538-.214 1.055-.595 1.436L4 17h5m6 0v1a3 3 0 11-6 0v-1m6 0H9',
    roles: ['learner', 'instructor', 'guardian'],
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
    roles: ['learner', 'instructor', 'guardian'],
    supportsDesktopSidebar: false,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
  // Instructor destinations
  {
    id: 'instructor-dashboard',
    path: '/instructor',
    labelKey: 'nav.primary.dashboard',
    descKey: 'nav.more.instructorDashboardDesc',
    icon: 'M3 13.125C3 12.504 3.504 12 4.125 12h2.25c.621 0 1.125.504 1.125 1.125v6.75C7.5 20.496 6.996 21 6.375 21h-2.25A1.125 1.125 0 013 19.875v-6.75zM9.75 8.625c0-.621.504-1.125 1.125-1.125h2.25c.621 0 1.125.504 1.125 1.125v11.25c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V8.625zM16.5 4.125c0-.621.504-1.125 1.125-1.125h2.25C20.496 3 21 3.504 21 4.125v15.75c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V4.125z',
    roles: ['instructor'],
    requiresInstructor: true,
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'instructor-courses',
    path: '/instructor/courses',
    labelKey: 'nav.primary.myCourses',
    descKey: 'nav.more.instructorCoursesDesc',
    icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
    roles: ['instructor'],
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
    roles: ['instructor'],
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: true,
  },
  {
    id: 'instructor-interviews',
    path: '/interviews',
    labelKey: 'nav.primary.interviews',
    descKey: 'nav.more.interviewsDesc',
    icon: 'M8.25 6.75h7.5M8.25 10.5h7.5M8.25 14.25h4.5M6 21h12a2.25 2.25 0 002.25-2.25V5.25A2.25 2.25 0 0018 3H6a2.25 2.25 0 00-2.25 2.25v13.5A2.25 2.25 0 006 21z',
    roles: ['instructor'],
    requiresInstructor: true,
    supportsDesktopSidebar: true,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  {
    id: 'instructor-team',
    path: '/instructor/team',
    labelKey: 'instructor.workspace.team',
    descKey: 'nav.more.instructorTeamDesc',
    icon: 'M4 20a6 6 0 0112 0M14 7a4 4 0 11-8 0 4 4 0 018 0zM20 20a6 6 0 00-3-5',
    roles: ['instructor'],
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
    roles: ['instructor'],
    requiresInstructor: true,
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
    roles: ['instructor'],
    requiresInstructor: true,
    supportsDesktopSidebar: true,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
  // Guardian destinations
  {
    id: 'guardian-family',
    path: '/guardian?tab=planner',
    labelKey: 'guardian.notebook.planner',
    mobileLabelKey: 'nav.primary.planner',
    descKey: 'nav.more.guardianFamilyDesc',
    icon: 'M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z',
    roles: ['guardian'],
    supportsDesktopSidebar: false,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  {
    id: 'guardian-children',
    path: '/guardian?tab=notebooks',
    labelKey: 'nav.primary.children',
    descKey: 'nav.more.guardianChildrenDesc',
    icon: 'M15 19.128a9.38 9.38 0 002.625.372 9.337 9.337 0 004.121-.952 4.125 4.125 0 00-7.533-2.493M15 19.128v-.003c0-1.113-.285-2.16-.786-3.07M15 19.128v.106A12.318 12.318 0 018.624 21c-2.331 0-4.512-.645-6.374-1.766l-.001-.109a6.375 6.375 0 0111.964-3.07M12 6.375a3.375 3.375 0 11-6.75 0 3.375 3.375 0 016.75 0zm8.25 2.25a2.625 2.625 0 11-5.25 0 2.625 2.625 0 015.25 0z',
    roles: ['guardian'],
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
    roles: ['guardian'],
    supportsDesktopSidebar: false,
    supportsTopBarPin: true,
    supportsLanding: false,
  },
  {
    id: 'guardian-alerts',
    path: '/guardian?tab=alerts',
    labelKey: 'nav.primary.alerts',
    descKey: 'nav.more.guardianAlertsDesc',
    icon: 'M15 17h5l-1.405-1.405A2.032 2.032 0 0118 14.158V11a6.002 6.002 0 00-4-5.659V5a2 2 0 10-4 0v.341C7.67 6.165 6 8.388 6 11v3.159c0 .538-.214 1.055-.595 1.436L4 17h5m6 0v1a3 3 0 11-6 0v-1m6 0H9',
    roles: ['guardian'],
    supportsDesktopSidebar: false,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
  // More hub — always last in mobile bottom bar
  {
    id: 'more',
    path: '/more',
    labelKey: 'nav.primary.more',
    descKey: 'nav.more.subtitle',
    icon: 'M4 6h16M4 12h16M4 18h16',
    roles: ['learner', 'instructor', 'guardian'],
    alwaysLastOnMobile: true,
    supportsDesktopSidebar: false,
    supportsTopBarPin: false,
    supportsLanding: false,
  },
] as const

const DESTINATION_MAP = new Map<NavDestinationId, NavDestination>(
  NAV_DESTINATIONS.map((d) => [d.id, d]),
)

export function getDestination(id: NavDestinationId): NavDestination | undefined {
  return DESTINATION_MAP.get(id)
}

export function isDestinationPermitted(
  dest: NavDestination,
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
): boolean {
  if (!dest.roles.includes(role)) return false
  if (dest.requiresInstructor && !hasFullInstructorRole) return false
  if (dest.id === 'opportunities' && !useAccountStatus().openingsAvailable.value) return false
  return true
}

export function permittedDestinations(
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
): NavDestination[] {
  return NAV_DESTINATIONS.filter((d) => isDestinationPermitted(d, role, hasFullInstructorRole))
}

export function defaultMobileTabsForRole(
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
  askTabChosen = false,
): NavDestinationId[] {
  if (role === 'instructor') {
    return hasFullInstructorRole
      ? ['instructor-dashboard', 'instructor-courses', 'instructor-inbox', 'more']
      : ['instructor-courses', 'instructor-inbox', 'instructor-team', 'more']
  }
  if (role === 'guardian') {
    return ['guardian-family', 'guardian-children', 'guardian-progress', 'guardian-alerts', 'more']
  }
  // With the Ask tab in the middle, Goals moves under More.
  return hasAskTab(role, askTabChosen)
    ? ['home', 'learn', 'live', 'more']
    : ['home', 'learn', 'goals', 'live', 'more']
}

export function defaultDesktopSidebarOrderForRole(
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
): NavDestinationId[] {
  if (role === 'instructor') {
    return hasFullInstructorRole
      ? [
          'instructor-dashboard',
          'instructor-interviews',
          'instructor-courses',
          'instructor-team',
          'instructor-workflows',
          'instructor-ai',
          'instructor-inbox',
          'skills',
          'community',
        ]
      : ['instructor-courses', 'instructor-inbox', 'instructor-team']
  }
  if (role === 'guardian') {
    return ['guardian-children', 'home', 'discussions', 'community', 'skills', 'goals']
  }
  return ['home', 'goals', 'discussions', 'opportunities', 'skills', 'community']
}

/**
 * Enforce mobile tab bar invariants:
 * - Only destinations permitted for the role.
 * - `more` is ALWAYS last and never duplicated.
 * - Total count is between 3 and 5 tabs (inclusive of `more`).
 * - `home` is optional — never forced back in if the user removed it, unless
 *   needed to satisfy the minimum of 3 tabs.
 */
export function normalizeMobileTabs(
  candidate: NavDestinationId[] | undefined,
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
  askTabChosen = false,
): NavDestinationId[] {
  const defaults = defaultMobileTabsForRole(role, hasFullInstructorRole, askTabChosen)
  const max = mobileTabMax(hasAskTab(role, askTabChosen))
  const raw = Array.isArray(candidate) && candidate.length > 0 ? candidate : defaults

  const seen = new Set<NavDestinationId>()
  const picked: NavDestinationId[] = []
  for (const id of raw) {
    if (id === 'more' || seen.has(id)) continue
    const dest = DESTINATION_MAP.get(id)
    if (!dest || !isDestinationPermitted(dest, role, hasFullInstructorRole)) continue
    seen.add(id)
    picked.push(id)
    if (picked.length >= max - 1) break
  }

  // Backfill from defaults if fewer than MOBILE_TAB_MIN - 1 non-More tabs.
  for (const fallbackId of defaults) {
    if (picked.length >= MOBILE_TAB_MIN - 1) break
    if (fallbackId === 'more' || seen.has(fallbackId)) continue
    const dest = DESTINATION_MAP.get(fallbackId)
    if (!dest || !isDestinationPermitted(dest, role, hasFullInstructorRole)) continue
    seen.add(fallbackId)
    picked.push(fallbackId)
  }

  picked.push('more')
  return picked
}

export function normalizeDesktopLayout(
  raw: Partial<DesktopRoleLayout> | undefined,
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
): DesktopRoleLayout {
  const defaultOrder = defaultDesktopSidebarOrderForRole(role, hasFullInstructorRole).filter((id) => {
    const dest = DESTINATION_MAP.get(id)
    return !dest || isDestinationPermitted(dest, role, hasFullInstructorRole)
  })
  const permittedSet = new Set(defaultOrder)

  const order: NavDestinationId[] = []
  const seen = new Set<NavDestinationId>()
  for (const id of raw?.order ?? []) {
    if (permittedSet.has(id) && !seen.has(id)) {
      seen.add(id)
      order.push(id)
    }
  }
  for (const id of defaultOrder) {
    if (!seen.has(id)) {
      seen.add(id)
      order.push(id)
    }
  }

  const hidden = (raw?.hidden ?? []).filter((id, idx, arr) =>
    permittedSet.has(id) && arr.indexOf(id) === idx,
  )

  const sections: DesktopSectionId[] = []
  const seenSections = new Set<DesktopSectionId>()
  for (const sec of raw?.sections ?? []) {
    if (DEFAULT_DESKTOP_SECTIONS.includes(sec) && !seenSections.has(sec)) {
      seenSections.add(sec)
      sections.push(sec)
    }
  }
  for (const sec of DEFAULT_DESKTOP_SECTIONS) {
    if (!seenSections.has(sec)) {
      seenSections.add(sec)
      sections.push(sec)
    }
  }

  const hiddenSections = (raw?.hiddenSections ?? []).filter((sec, idx, arr) =>
    DEFAULT_DESKTOP_SECTIONS.includes(sec) && arr.indexOf(sec) === idx,
  )

  return { order, hidden, sections, hiddenSections }
}

export function normalizeTopBarPinned(
  raw: unknown,
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
): NavDestinationId[] {
  if (!Array.isArray(raw)) return []
  const out: NavDestinationId[] = []
  const seen = new Set<NavDestinationId>()
  for (const id of raw) {
    if (typeof id !== 'string' || seen.has(id as NavDestinationId)) continue
    const dest = DESTINATION_MAP.get(id as NavDestinationId)
    if (!dest || !dest.supportsTopBarPin) continue
    if (!isDestinationPermitted(dest, role, hasFullInstructorRole)) continue
    seen.add(dest.id)
    out.push(dest.id)
    if (out.length >= TOPBAR_PIN_MAX) break
  }
  return out
}

export function isLandingPermitted(
  path: string,
  role: NavSurfaceRole,
  hasFullInstructorRole: boolean,
): boolean {
  if (path === 'auto') return true
  const basePath = path.split('?')[0]
  const dest = NAV_DESTINATIONS.find(
    (d) => d.supportsLanding && (d.path === path || d.path.split('?')[0] === basePath),
  )
  if (!dest) return false
  return isDestinationPermitted(dest, role, hasFullInstructorRole)
}

function readRolePinnedRaw(
  cfg: TopBarPinnedConfig | null,
  role: NavSurfaceRole,
  activeRole: NavSurfaceRole,
): unknown {
  if (!cfg) return []
  if (Array.isArray(cfg)) {
    // Legacy flat array applies only to the active role; other roles start empty.
    return role === activeRole ? cfg : []
  }
  if (typeof cfg === 'object') {
    return cfg[role] ?? []
  }
  return []
}

function landingPageKey() {
  return `nav.landing_page_${customizationPlatform()}`
}

export function configuredLandingPage(key = landingPageKey()): string {
  const { byKey } = useSettings()
  const entry = byKey.value.get(key)
  if (entry && !entry.is_default) return entry.current_value
  return byKey.value.get('nav.landing_page')?.current_value ?? 'auto'
}

export function useNavigationLayout() {
  const modeApi = useMode()
  const { isInstructor, isParent } = useAccountStatus()

  const mobileTabsSetting = useSetting<MobileTabsConfig>('nav.mobile_tabs')
  const desktopLayoutSetting = useSetting<DesktopLayoutConfig>('nav.desktop_layout')
  const topBarPinnedSetting = useSetting<TopBarPinnedConfig>('nav.topbar_pinned')
  const landingKey = landingPageKey()
  const landingPageSetting = useSetting<string>(landingKey)
  const askTabChosen = useAskTab()

  const activeRole = computed<NavSurfaceRole>(() => {
    const m = modeApi.mode?.value
    if (m === 'instructor' || m === 'guardian' || m === 'learner') return m
    if (modeApi.isInstructorMode?.value) return 'instructor'
    if (isParent.value) return 'guardian'
    return 'learner'
  })
  const askTab = computed(() => hasAskTab(activeRole.value, askTabChosen.value))

  function getMobileTabsForRole(role: NavSurfaceRole): NavDestinationId[] {
    const cfg = mobileTabsSetting.ref.value
    const roleCfg = cfg && typeof cfg === 'object' ? cfg[role] : undefined
    return normalizeMobileTabs(roleCfg, role, isInstructor.value, askTabChosen.value)
  }

  function getDesktopLayoutForRole(role: NavSurfaceRole): DesktopRoleLayout {
    const cfg = desktopLayoutSetting.ref.value
    const roleCfg = cfg && typeof cfg === 'object' ? cfg[role] : undefined
    return normalizeDesktopLayout(roleCfg, role, isInstructor.value)
  }

  function getTopBarPinnedForRole(role: NavSurfaceRole): NavDestinationId[] {
    const raw = readRolePinnedRaw(topBarPinnedSetting.ref.value, role, activeRole.value)
    return normalizeTopBarPinned(raw, role, isInstructor.value)
  }

  function getLandingPageForRole(role: NavSurfaceRole): string {
    const val = configuredLandingPage(landingKey)
    return isLandingPermitted(val, role, isInstructor.value) ? val : 'auto'
  }

  const mobileTabIds = computed<NavDestinationId[]>(() => getMobileTabsForRole(activeRole.value))

  const mobileTabs = computed<NavDestination[]>(() =>
    mobileTabIds.value
      .map((id) => DESTINATION_MAP.get(id))
      .filter((d): d is NavDestination => Boolean(d)),
  )

  /** Destinations permitted for this role that the mobile tab bar does not reach, directly or through a hub. */
  const moreDestinations = computed<NavDestination[]>(() => {
    const pinnedSet = new Set(mobileTabs.value.flatMap((tab) => [tab.id, ...tab.contains ?? []]))
    return permittedDestinations(activeRole.value, isInstructor.value).filter(
      (d) => d.id !== 'more' && !pinnedSet.has(d.id),
    )
  })

  const desktopLayout = computed<DesktopRoleLayout>(() => getDesktopLayoutForRole(activeRole.value))

  const desktopPrimaryNav = computed<NavDestination[]>(() => {
    const hiddenSet = new Set(desktopLayout.value.hidden)
    return desktopLayout.value.order
      .filter((id) => !hiddenSet.has(id))
      .map((id) => DESTINATION_MAP.get(id))
      .filter((d): d is NavDestination => Boolean(d))
  })

  const desktopHiddenNav = computed<NavDestination[]>(() =>
    desktopLayout.value.hidden
      .map((id) => DESTINATION_MAP.get(id))
      .filter((d): d is NavDestination => Boolean(d)),
  )

  const topBarPinnedIds = computed<NavDestinationId[]>(() =>
    getTopBarPinnedForRole(activeRole.value),
  )

  const topBarPinned = computed<NavDestination[]>(() =>
    topBarPinnedIds.value
      .map((id) => DESTINATION_MAP.get(id))
      .filter((d): d is NavDestination => Boolean(d)),
  )

  const landingPage = computed<string>(() => getLandingPageForRole(activeRole.value))

  function requireSetting(key: string) {
    if (!useSettings().byKey.value.has(key)) throw new Error(`Setting unavailable: ${key}`)
  }

  async function saveMobileTabsForRole(role: NavSurfaceRole, ids: NavDestinationId[]) {
    requireSetting('nav.mobile_tabs')
    const current =
      mobileTabsSetting.ref.value && typeof mobileTabsSetting.ref.value === 'object'
        ? { ...mobileTabsSetting.ref.value }
        : {}
    current[role] = normalizeMobileTabs(ids, role, isInstructor.value, askTabChosen.value)
    await mobileTabsSetting.set(current)
  }

  async function resetMobileTabsForRole(role: NavSurfaceRole) {
    requireSetting('nav.mobile_tabs')
    const current =
      mobileTabsSetting.ref.value && typeof mobileTabsSetting.ref.value === 'object'
        ? { ...mobileTabsSetting.ref.value }
        : {}
    delete current[role]
    if (Object.keys(current).length === 0) {
      await mobileTabsSetting.reset()
    } else {
      await mobileTabsSetting.set(current)
    }
  }

  async function saveDesktopLayoutForRole(role: NavSurfaceRole, layout: DesktopRoleLayout) {
    requireSetting('nav.desktop_layout')
    const current =
      desktopLayoutSetting.ref.value && typeof desktopLayoutSetting.ref.value === 'object'
        ? { ...desktopLayoutSetting.ref.value }
        : {}
    current[role] = normalizeDesktopLayout(layout, role, isInstructor.value)
    await desktopLayoutSetting.set(current)
  }

  async function resetDesktopLayoutForRole(role: NavSurfaceRole) {
    requireSetting('nav.desktop_layout')
    const current =
      desktopLayoutSetting.ref.value && typeof desktopLayoutSetting.ref.value === 'object'
        ? { ...desktopLayoutSetting.ref.value }
        : {}
    delete current[role]
    if (Object.keys(current).length === 0) {
      await desktopLayoutSetting.reset()
    } else {
      await desktopLayoutSetting.set(current)
    }
  }

  async function saveTopBarPinnedForRole(role: NavSurfaceRole, ids: NavDestinationId[]) {
    requireSetting('nav.topbar_pinned')
    const prev = topBarPinnedSetting.ref.value
    const map: Partial<Record<NavSurfaceRole, NavDestinationId[]>> =
      prev && !Array.isArray(prev) && typeof prev === 'object'
        ? { ...prev }
        : Array.isArray(prev) && prev.length > 0
          ? { [activeRole.value]: prev }
          : {}
    map[role] = normalizeTopBarPinned(ids, role, isInstructor.value)
    await topBarPinnedSetting.set(map)
  }

  async function resetTopBarPinnedForRole(role: NavSurfaceRole) {
    requireSetting('nav.topbar_pinned')
    const prev = topBarPinnedSetting.ref.value
    if (!prev || Array.isArray(prev)) {
      if (role === activeRole.value) await topBarPinnedSetting.reset()
      return
    }
    const map = { ...prev }
    delete map[role]
    if (Object.keys(map).length === 0) {
      await topBarPinnedSetting.reset()
    } else {
      await topBarPinnedSetting.set(map)
    }
  }

  async function saveTopBarPinned(ids: NavDestinationId[]) {
    await saveTopBarPinnedForRole(activeRole.value, ids)
  }

  async function saveLandingPageForRole(role: NavSurfaceRole, path: string) {
    requireSetting(landingKey)
    if (path === 'auto') {
      await landingPageSetting.reset()
      return
    }
    const canonical = path.split('?')[0] ?? path
    if (isLandingPermitted(canonical, role, isInstructor.value)) {
      await landingPageSetting.set(canonical)
    }
  }

  async function saveLandingPage(path: string) {
    await saveLandingPageForRole(activeRole.value, path)
  }

  return {
    activeRole,
    /** The raised Ask tab holds the middle of the active role's phone tab bar. */
    askTab,
    /** `ui.chat_entry` chooses the Ask tab (which only the learner bar shows). */
    askTabChosen,
    isInstructor,
    isParent,
    mobileTabIds,
    mobileTabs,
    moreDestinations,
    desktopLayout,
    desktopPrimaryNav,
    desktopHiddenNav,
    topBarPinnedIds,
    topBarPinned,
    landingPage,
    getMobileTabsForRole,
    getDesktopLayoutForRole,
    getTopBarPinnedForRole,
    getLandingPageForRole,
    saveMobileTabsForRole,
    resetMobileTabsForRole,
    saveDesktopLayoutForRole,
    resetDesktopLayoutForRole,
    saveTopBarPinnedForRole,
    resetTopBarPinnedForRole,
    saveTopBarPinned,
    saveLandingPageForRole,
    saveLandingPage,
  }
}
