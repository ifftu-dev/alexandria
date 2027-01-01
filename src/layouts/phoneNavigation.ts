import type { RouteLocationNormalizedLoaded } from 'vue-router'
import type { MessageKey } from '@/i18n/keys'

export const phoneTabs = [
  {
    labelKey: 'nav.primary.home',
    path: '/home',
    icon: 'M3 12l2-2m0 0l7-7 7 7M5 10v10a1 1 0 001 1h3m10-11l2 2m-2-2v10a1 1 0 01-1 1h-3m-6 0a1 1 0 001-1v-4a1 1 0 011-1h2a1 1 0 011 1v4a1 1 0 001 1m-6 0h6',
  },
  {
    labelKey: 'nav.primary.goals',
    path: '/goals',
    icon: '',
  },
  {
    labelKey: 'nav.primary.classes',
    path: '/classrooms',
    icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
  },
  {
    labelKey: 'nav.primary.tutoring',
    path: '/tutoring',
    icon: 'M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z',
  },
  {
    labelKey: 'nav.primary.more',
    path: '/more',
    icon: 'M4 6h16M4 12h16M4 18h16',
  },
] as const

export const instructorPhoneTabs = [
  { labelKey: 'nav.primary.dashboard', path: '/instructor', icon: 'M3 13.125C3 12.504 3.504 12 4.125 12h2.25c.621 0 1.125.504 1.125 1.125v6.75C7.5 20.496 6.996 21 6.375 21h-2.25A1.125 1.125 0 013 19.875v-6.75zM9.75 8.625c0-.621.504-1.125 1.125-1.125h2.25c.621 0 1.125.504 1.125 1.125v11.25c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V8.625zM16.5 4.125c0-.621.504-1.125 1.125-1.125h2.25C20.496 3 21 3.504 21 4.125v15.75c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V4.125z' },
  { labelKey: 'nav.primary.myCourses', path: '/instructor/courses', icon: 'M3 5q4-2 9 1 5-3 9-1v14q-4-2-9 1-5-3-9-1zM12 6v14' },
  { labelKey: 'nav.primary.inbox', path: '/instructor/inbox', icon: 'M3 15l3-10h12l3 10v5H3zM3 15h5l2 2h4l2-2h5' },
  { labelKey: 'nav.primary.more', path: '/more', icon: 'M4 6h16M4 12h16M4 18h16' },
] as const

// Titles for routes that are not on the tab bar. Tabs are personalised, so
// any top-level destination can sit behind More. Pages can supply a more
// specific title once their content is available.
export const routeTitles: Readonly<Record<string, MessageKey>> = {
  home: 'nav.primary.home',
  'learn-hub': 'nav.primary.learn',
  'live-hub': 'nav.primary.live',
  tutoring: 'nav.sections.liveTutoring',
  classrooms: 'nav.sections.classrooms',
  skills: 'nav.primary.skills',
  'instructor-team': 'instructor.workspace.team',
  courses: 'courses.index.title',
  'course-detail': 'courses.index.title',
  'guardian-children': 'nav.primary.children',
  'guardian-child-detail': 'nav.primary.children',
  'instructor-dashboard': 'instructor.dashboard.title',
  'instructor-course-learners': 'instructor.courseLearners.eyebrow',
  'instructor-inbox': 'instructor.inbox.title',
  'instructor-review': 'instructor.submissionReview.title',
  'instructor-workflows': 'instructor.studio.workflows',
  'instructor-ai': 'instructor.studio.aiSettings',
  'composer-new': 'instructor.compose.newCourse',
  composer: 'instructor.studio.courseCreator',
  'instructor-courses': 'instructor.myCourses.title',
  opinions: 'opinions.index.title',
  'opinion-create': 'opinions.new.title',
  'opinion-detail': 'opinions.index.title',
  'legacy-opinion-detail': 'opinions.index.title',
  classroom: 'nav.sections.classrooms',
  'classroom-settings': 'classrooms.settings.title',
  'classroom-requests': 'classrooms.requests.title',
  interviews: 'interviews.index.title',
  'interview-review': 'nav.primary.interviews',
  'panel-review': 'nav.primary.interviews',
  'interview-room': 'nav.primary.interviews',
  'skills-import': 'skills.bootstrap.title',
  assessment: 'learn.player.elementType.assessment',
  'hosted-assessment': 'learn.player.elementType.assessment',
  'skill-detail': 'nav.primary.skills',
  goals: 'goals.index.title',
  opportunities: 'nav.primary.opportunities',
  'opportunity-open': 'opportunities.page.phoneTitle',
  opportunity: 'opportunities.page.phoneTitle',
  'opportunity-gap': 'opportunities.gapPage.phoneTitle',
  'openings-unavailable': 'opportunities.page.phoneTitle',
  'org-openings': 'opportunities.orgs.openings',
  'user-profile': 'settings.profile.title',
  'my-profile': 'nav.userMenu.myProfile',
  'community-import': 'nav.primary.community',
  community: 'nav.primary.community',
  'community-proposal': 'nav.primary.community',
  'community-new': 'nav.primary.community',
  'community-setup': 'nav.primary.community',
  'community-council': 'nav.primary.community',
  learning: 'nav.userMenu.myLearning',
  credentials: 'credentials.page.title',
  sponsor: 'dashboard.sponsor.title',
  'credential-detail': 'credentials.title',
  'activity-log': 'dashboard.activityLog.title',
  reputation: 'dashboard.reputation.title',
  'network-status': 'network.title',
  'sync-status': 'dashboard.sync.title',
  'dashboard-sentinel': 'sentinel.title',
  'dashboard-sentinel-holdout-evaluate': 'sentinel.holdoutEval.title',
  'dashboard-sentinel-companion': 'sentinel.title',
  'dashboard-sentinel-cheat-test': 'sentinel.cheatTest.title',
  'plugins-installed': 'plugins.installed.title',
  'plugins-browse': 'plugins.browse.title',
  'plugin-docs': 'plugins.installed.title',
  'public-instructor-profile': 'settings.profile.title',
  notifications: 'notifications.title',
  'learner-notebook': 'learn.notebook.title',
  'candidate-interviews': 'interviews.candidate.title',
  'safety-contacts': 'guardian.safety.contacts',
  'local-child-create': 'profile.family.create',
  more: 'nav.primary.more',
  settings: 'settings.nav.heading',
  'not-found': 'common.notFound.title',
}

type BackTo = (route: RouteLocationNormalizedLoaded) => string
const backToClass: BackTo = route => `/classrooms/${String(route.params.id)}`
const backToSentinel: BackTo = () => '/dashboard/sentinel'
const backToCommunity: BackTo = () => '/community'
const backToDiscussions: BackTo = () => '/discussions'

// Where the phone top bar's Back leads: the same place as the page's own back
// link, which the phone layout hides. Other routes go back in history.
export const routeBacks: Readonly<Record<string, BackTo>> = {
  'guardian-child-detail': () => '/guardian',
  'classroom-settings': backToClass,
  'classroom-requests': backToClass,
  'opinion-create': backToDiscussions,
  'opinion-detail': backToDiscussions,
  'community-new': backToCommunity,
  'community-proposal': backToCommunity,
  'community-setup': backToCommunity,
  'community-council': backToCommunity,
  'credential-detail': () => '/skills?tab=credentials',
  'plugin-docs': () => '/settings/plugins',
  'dashboard-sentinel-holdout-evaluate': backToSentinel,
  'dashboard-sentinel-companion': backToSentinel,
  'dashboard-sentinel-cheat-test': backToSentinel,
}
