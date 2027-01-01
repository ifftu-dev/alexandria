import type { WorkspaceId } from '@/workspaces/registry'

/** Hiring is one list, so it has no tour. */
export const TOUR_WORKSPACES = ['learn', 'teach', 'family'] as const satisfies readonly WorkspaceId[]
export type TourWorkspace = (typeof TOUR_WORKSPACES)[number]
export const hasTour = (id: WorkspaceId): id is TourWorkspace => (TOUR_WORKSPACES as readonly string[]).includes(id)

/** Where a tour starts. Teach's is its dashboard, which holds the New menu. */
export const TOUR_HOME: Record<TourWorkspace, string> = { learn: '/home', teach: '/instructor', family: '/guardian' }

/** A stop: the control it outlines, and the copy under `common.tour.stops.<copy>`. */
export interface Stop {
  id: string
  target: string
  copy: string
  /** A stop that asks for choices. */
  panel?: 'learner' | 'guardian'
}

const tab = (id: string) => `[data-testid="mobile-tab-${id}"]`
const nav = (id: string) => `[data-tour="nav-${id}"]`
const PROFILE = '[data-tour="profile-menu"]'
// The learner's online status stop rings their own avatar, which carries their dot.
const PRESENCE: Stop = { id: 'presence', target: PROFILE, copy: 'learnerPresence', panel: 'learner' }

export function stopsFor(tour: TourWorkspace, phone: boolean): Stop[] {
  const back: Stop = { id: 'learn', target: phone ? tab('ws:learn') : '[data-tour="workspace-learn"]', copy: 'backToLearn' }
  const entry = phone ? tab : nav
  if (tour === 'teach') {
    return [
      { id: 'new', target: '[data-tour="new"]', copy: 'instructorNew' },
      { id: 'courses', target: entry('instructor-courses'), copy: 'instructorCourses' },
      { id: 'inbox', target: entry('instructor-inbox'), copy: 'instructorInbox' },
      phone
        ? { id: 'more', target: tab('more'), copy: 'instructorMore' }
        : { id: 'classes', target: nav('classrooms'), copy: 'instructorClasses' },
      back,
    ]
  }
  if (tour === 'family') {
    return [
      { id: 'children', target: entry('guardian-children'), copy: 'guardianChildren' },
      { id: 'presence', target: phone ? tab('guardian-children') : '[data-tour="child-cards"]', copy: 'guardianPresence', panel: 'guardian' },
      { id: 'planner', target: entry('guardian-family'), copy: 'guardianPlanner' },
      { id: 'alerts', target: entry('guardian-alerts'), copy: 'guardianAlerts' },
      back,
    ]
  }
  const head: Stop[] = [
    { id: 'resume', target: '[data-testid="home-resume"]', copy: 'learnerResume' },
    { id: 'courses', target: '[data-testid="home-widget-courses"]', copy: 'learnerCourses' },
  ]
  if (phone) {
    return [...head,
      { id: 'learn', target: tab('learn'), copy: 'learnerLearn' },
      { id: 'live', target: tab('live'), copy: 'learnerLive' },
      { id: 'ask', target: tab('ask'), copy: 'learnerAsk' },
      { id: 'more', target: tab('more'), copy: 'learnerMore' },
      { id: 'profile', target: PROFILE, copy: 'learnerProfile' }, PRESENCE]
  }
  return [...head,
    { id: 'skills', target: nav('skills'), copy: 'learnerSkills' },
    { id: 'graph', target: '[data-tour="skill-graph"]', copy: 'learnerGraph' },
    { id: 'workspaces', target: '[data-tour="add-workspace"]', copy: 'learnerWorkspaces' },
    { id: 'search', target: '.topbar-search', copy: 'learnerSearch' }, PRESENCE]
}
