import {
  createRouter,
  createWebHistory,
  isNavigationFailure,
  NavigationFailureType,
  type RouteLocationNormalized,
} from 'vue-router'
import type { AccountRole } from '@/types'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    // ---- Auth (blank layout) ----
    {
      path: '/profiles',
      name: 'profiles',
      component: () => import('@/pages/ProfileSelect.vue'),
      meta: { layout: 'blank' },
    },
    {
      path: '/onboarding',
      name: 'onboarding',
      component: () => import('@/pages/Onboarding.vue'),
      meta: { layout: 'blank' },
    },
    {
      // Shown when the profile data on disk is from a build this one
      // refuses to open. App.vue routes here from initialize().
      path: '/incompatible-data',
      name: 'incompatible-data',
      component: () => import('@/pages/IncompatibleData.vue'),
      meta: { layout: 'blank' },
    },
    {
      // Holding screen for minor learners whose profile awaits guardian
      // activation. The global guard below funnels gated profiles here.
      path: '/guardian-gate',
      name: 'guardian-gate',
      component: () => import('@/pages/GuardianGate.vue'),
      meta: { layout: 'blank' },
    },

    // ---- App routes (app layout, wallet required) ----
    {
      path: '/',
      redirect: '/home',
    },
    {
      path: '/home',
      name: 'home',
      component: () => import('@/pages/Home.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/more',
      name: 'more',
      component: () => import('@/pages/More.vue'),
      meta: { layout: 'app' },
    },

    {
      path: '/safety/help',
      name: 'safety-help',
      component: () => import('@/pages/safety/Help.vue'),
      meta: { layout: 'blank' },
    },
    {
      path: '/safety/contacts',
      name: 'safety-contacts',
      component: () => import('@/pages/safety/Contacts.vue'),
      meta: { layout: 'app' },
    },

    // Courses — catalog
    {
      path: '/courses',
      name: 'courses',
      component: () => import('@/pages/courses/Index.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/courses/:id',
      name: 'course-detail',
      component: () => import('@/pages/courses/Detail.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/courses/:id/report',
      name: 'course-report',
      component: () => import('@/pages/governance/council/ReportCopying.vue'),
      meta: { layout: 'app' },
    },

    // Guardian (parent role) — children oversight
    {
      path: '/guardian',
      name: 'guardian-children',
      component: () => import('@/pages/guardian/Children.vue'),
      meta: { layout: 'app', requiresRole: 'parent' },
    },
    {
      path: '/guardian/child/:linkId',
      name: 'guardian-child-detail',
      component: () => import('@/pages/guardian/ChildDetail.vue'),
      meta: { layout: 'app', requiresRole: 'parent' },
    },

    {
      path: '/guardian/local-child',
      name: 'local-child-create',
      component: () => import('@/pages/LocalChildCreate.vue'),
      meta: { layout: 'app', requiresRole: 'parent' },
    },
    {
      path: '/profile/local-notebook',
      name: 'local-child-notebook',
      component: () => import('@/pages/LocalChildNotebook.vue'),
      meta: { layout: 'blank' },
    },
    {
      path: '/profile/handover',
      name: 'profile-handover',
      component: () => import('@/pages/ProfileHandover.vue'),
      meta: { layout: 'blank' },
    },

    // Instructor — dashboard, learners, inbox
    {
      path: '/instructor',
      name: 'instructor-dashboard',
      component: () => import('@/pages/instructor/Dashboard.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/instructor/courses/:id/learners',
      name: 'instructor-course-learners',
      component: () => import('@/pages/instructor/CourseLearners.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/instructor/team',
      name: 'instructor-team',
      component: () => import('@/pages/instructor/TeachingTeam.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/instructor/inbox',
      name: 'instructor-inbox',
      component: () => import('@/pages/instructor/Inbox.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/instructor/review/:id',
      name: 'instructor-review',
      component: () => import('@/pages/instructor/SubmissionReview.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },

    {
      path: '/instructor/workflows',
      name: 'instructor-workflows',
      component: () => import('@/pages/instructor/Workflows.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/instructor/ai',
      name: 'instructor-ai',
      component: () => import('@/pages/instructor/AiSettings.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    // Instructor — unified composer (courses + tutorials)
    {
      path: '/instructor/composer/new',
      name: 'composer-new',
      component: () => import('@/pages/instructor/Composer.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/instructor/composer/:id',
      name: 'composer',
      component: () => import('@/pages/instructor/Composer.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/instructor/courses',
      name: 'instructor-courses',
      component: () => import('@/pages/instructor/MyCourses.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    // Discussions — credential-qualified peer threads
    {
      path: '/discussions',
      alias: '/opinions',
      name: 'opinions',
      component: () => import('@/pages/opinions/Index.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/discussions/new',
      alias: '/opinions/new',
      name: 'opinion-create',
      component: () => import('@/pages/opinions/New.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/opinions/examples/:id',
      redirect: '/discussions',
    },
    {
      path: '/discussions/legacy/:id',
      alias: '/opinions/legacy/:id',
      name: 'legacy-opinion-detail',
      component: () => import('@/pages/opinions/LegacyDetail.vue'),
    },
    {
      path: '/discussions/:id',
      alias: '/opinions/:id',
      name: 'opinion-detail',
      component: () => import('@/pages/opinions/Detail.vue'),
      meta: { layout: 'app' },
    },

    {
      path: '/learning/notebook',
      name: 'learner-notebook',
      component: () => import('@/pages/learn/LearnerNotebook.vue'),
      meta: { layout: 'app' },
    },
    // The learner's phone hubs: Learn and Live, each with its sections under `?tab=`.
    {
      path: '/learn',
      name: 'learn-hub',
      component: () => import('@/pages/learn/Index.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/live',
      name: 'live-hub',
      component: () => import('@/pages/live/Index.vue'),
      meta: { layout: 'app' },
    },
    // Learning player
    {
      path: '/learn/:id',
      name: 'learn',
      component: () => import('@/pages/learn/Player.vue'),
      meta: { layout: 'app' },
    },

    // Classrooms
    {
      path: '/classrooms',
      name: 'classrooms',
      component: () => import('@/pages/classrooms/Index.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/classrooms/:id',
      name: 'classroom',
      component: () => import('@/pages/classrooms/Classroom.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/classrooms/:id/settings',
      name: 'classroom-settings',
      component: () => import('@/pages/classrooms/Settings.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/classrooms/:id/requests',
      name: 'classroom-requests',
      component: () => import('@/pages/classrooms/JoinRequests.vue'),
      meta: { layout: 'app' },
    },

    // Live Tutoring
    {
      path: '/tutoring',
      name: 'tutoring',
      component: () => import('@/pages/tutoring/Index.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/tutoring/:id',
      name: 'tutoring-session',
      component: () => import('@/pages/tutoring/Session.vue'),
      meta: { layout: 'app' },
    },
    // The candidate's side of an interview held in Alexandria. Same call
    // screen as tutoring, but an interview: no invite to share, and leaving
    // returns to the interview's waiting room.
    {
      path: '/interview-call/:id',
      name: 'interview-call',
      component: () => import('@/pages/tutoring/Session.vue'),
      meta: { layout: 'app' },
    },

    // Structured interviews — reuses the live tutoring media transport.
    {
      path: '/interviews',
      name: 'interviews',
      component: () => import('@/pages/interviews/Index.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/interviews/:id',
      name: 'interview-session',
      component: () => import('@/pages/interviews/Session.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    {
      path: '/interviews/:id/review',
      name: 'interview-review',
      component: () => import('@/pages/interviews/Review.vue'),
      meta: { layout: 'app', requiresInstructorMode: true },
    },
    // A seat on an organisation's interview panel, opened from a join link.
    // Same pages as a local interview, without instructor mode: a hiring
    // manager on a panel need not teach.
    {
      path: '/panel/:id',
      name: 'panel-session',
      component: () => import('@/pages/interviews/Session.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/panel/:id/review',
      name: 'panel-review',
      component: () => import('@/pages/interviews/Review.vue'),
      meta: { layout: 'app' },
    },
    // The candidate's interviews: invitations, the next interview, offers,
    // panel seats held here and answers sent. No Instructor mode: anyone can
    // be invited. Distinct from the interviewer's `/interviews` list.
    // One application this device made to an opening: its stage, what it
    // shares, and withdrawal. Opened from the apply sheet's receipt.
    {
      path: '/applications/:id',
      name: 'application',
      component: () => import('@/pages/applications/Application.vue'),
      meta: { layout: 'app', openings: true },
    },
    {
      path: '/my-interviews',
      name: 'candidate-interviews',
      component: () => import('@/pages/interviews/Mine.vue'),
      meta: { layout: 'app', openings: true },
    },
    // The candidate's way into an interview held in Alexandria.
    {
      path: '/interview-room/:id',
      name: 'interview-room',
      component: () => import('@/pages/interviews/CandidateRoom.vue'),
      meta: { layout: 'app', openings: true },
    },

    // Skills & Taxonomy
    {
      path: '/skills',
      name: 'skills',
      component: () => import('@/pages/skills/Index.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/skills/import',
      name: 'skills-import',
      component: () => import('@/pages/skills/BootstrapUpload.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/assessment/hosted/:requestId',
      name: 'hosted-assessment',
      component: () => import('@/pages/learn/HostedAttempt.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/assessment/:skillId',
      name: 'assessment',
      component: () => import('@/pages/learn/AssessmentRunner.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/skills/:id',
      name: 'skill-detail',
      component: () => import('@/pages/skills/Detail.vue'),
      meta: { layout: 'app' },
    },

    // Learning goals + instructor public graphs
    {
      path: '/goals',
      name: 'goals',
      component: () => import('@/pages/goals/Index.vue'),
      meta: { layout: 'app' },
    },
    // Where an opening leads on a profile without Opportunities.
    {
      path: '/openings-unavailable',
      name: 'openings-unavailable',
      component: () => import('@/pages/opportunities/Unavailable.vue'),
      meta: { layout: 'app' },
    },
    // Opportunities: openings the learner opened, the gap against each, and
    // `/opportunities/open`, which reads a listing a link or directory staged.
    {
      path: '/opportunities',
      name: 'opportunities',
      component: () => import('@/pages/opportunities/Index.vue'),
      meta: { layout: 'app', openings: true },
    },
    {
      path: '/opportunities/open',
      name: 'opportunity-open',
      component: () => import('@/pages/opportunities/Detail.vue'),
      props: { opening: true },
      meta: { layout: 'app', openings: true },
    },
    {
      path: '/opportunities/:id',
      name: 'opportunity',
      component: () => import('@/pages/opportunities/Detail.vue'),
      meta: { layout: 'app', openings: true },
    },
    {
      path: '/opportunities/:id/gap',
      name: 'opportunity-gap',
      component: () => import('@/pages/opportunities/Gap.vue'),
      meta: { layout: 'app', openings: true },
    },
    {
      path: '/u/:id/teaching',
      name: 'public-instructor-profile',
      component: () => import('@/pages/u/TeachingProfile.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/u/:id',
      name: 'user-profile',
      component: () => import('@/pages/u/InstructorGraph.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/profile',
      name: 'my-profile',
      component: () => import('@/pages/ProfileMe.vue'),
      meta: { layout: 'app' },
    },

    // Community: councils on test networks, and governance genesis review and
    // trust-anchor pinning.
    {
      path: '/community',
      name: 'community',
      component: () => import('@/pages/governance/council/Community.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/community/proposals/new',
      name: 'community-new',
      component: () => import('@/pages/governance/council/NewProposal.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/community/proposals/:id',
      name: 'community-proposal',
      component: () => import('@/pages/governance/council/Proposal.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/community/reports/:id',
      name: 'community-report',
      component: () => import('@/pages/governance/council/Report.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/community/setup',
      name: 'community-setup',
      component: () => import('@/pages/governance/council/SetUp.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/community/council',
      name: 'community-council',
      component: () => import('@/pages/governance/council/Members.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/community/import',
      name: 'community-import',
      component: () => import('@/pages/governance/ImportGenesis.vue'),
      meta: { layout: 'app' },
    },

    // Dashboard surfaces — flattened to plain top-level paths.
    {
      path: '/learning',
      name: 'learning',
      component: () => import('@/pages/dashboard/Courses.vue'),
      meta: { layout: 'app' },
    },
    // Credentials live on the Skills & Credentials page; `?skill=` filters My skills.
    {
      path: '/credentials',
      name: 'credentials',
      redirect: (to) => ({ path: '/skills', query: { ...to.query, tab: typeof to.query.skill === 'string' ? 'skills' : 'credentials' } }),
    },
    {
      path: '/sponsor',
      name: 'sponsor',
      component: () => import('@/pages/dashboard/Sponsor.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/credentials/:id',
      name: 'credential-detail',
      component: () => import('@/pages/dashboard/CredentialDetail.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/activity-log',
      name: 'activity-log',
      component: () => import('@/pages/dashboard/ActivityLog.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/reputation',
      name: 'reputation',
      component: () => import('@/pages/dashboard/Reputation.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/network',
      name: 'network-status',
      component: () => import('@/pages/dashboard/Network.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/sync',
      name: 'sync-status',
      component: () => import('@/pages/dashboard/Sync.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/dashboard/sentinel',
      name: 'dashboard-sentinel',
      component: () => import('@/pages/dashboard/Sentinel.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/dashboard/sentinel/holdout-evaluate',
      name: 'dashboard-sentinel-holdout-evaluate',
      component: () => import('@/pages/dashboard/sentinel/HoldoutEvaluate.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/dashboard/sentinel/companion',
      name: 'dashboard-sentinel-companion',
      component: () => import('@/pages/dashboard/sentinel/CompanionJoin.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/dashboard/sentinel/cheat-test',
      name: 'dashboard-sentinel-cheat-test',
      component: () => import('@/pages/dashboard/sentinel/CheatTest.vue'),
      meta: { layout: 'app' },
    },
    // Community plugins.
    {
      path: '/plugins',
      name: 'plugins-installed',
      component: () => import('@/pages/plugins/Installed.vue'),
      meta: { layout: 'app' },
    },
    {
      path: '/plugins/browse',
      name: 'plugins-browse',
      component: () => import('@/pages/plugins/Browse.vue'),
      meta: { layout: 'app' },
    },

    // Plugin documentation — full page (reached from Settings → Plugins).
    // Declared before the catch-all settings route so it isn't swallowed
    // by `/settings/:section?`.
    {
      path: '/settings/plugins/:cid/docs',
      name: 'plugin-docs',
      component: () => import('@/pages/PluginDocs.vue'),
      meta: { layout: 'app' },
    },

    // An organisation's public openings (Settings → Organisations → Openings).
    // Declared before the catch-all settings route.
    {
      path: '/settings/organisations/:org/openings',
      name: 'org-openings',
      component: () => import('@/pages/opportunities/OrgOpenings.vue'),
      meta: { layout: 'app', openings: true },
    },

    // The notifications inbox: every badge, banner and push lands here.
    {
      path: '/notifications',
      name: 'notifications',
      component: () => import('@/pages/Notifications.vue'),
      meta: { layout: 'app' },
    },

    // Requests from organisations used to live under "directories". Kept as
    // a redirect: a finished assessment and older links still point here.
    {
      path: '/settings/directories',
      redirect: '/settings/organisations',
    },

    // Settings — full-page, section-deep-linkable (/settings/:section).
    // `/settings/plugins/:cid` renders one plugin's settings page inside the
    // same shell (one route record, so the Settings page and its search stay
    // mounted when opening a plugin).
    {
      path: '/settings/:section?/:cid?',
      name: 'settings',
      component: () => import('@/pages/Settings.vue'),
      meta: { layout: 'app' },
    },

    // Anything unmatched. Retired routes are deleted rather than redirected,
    // so a stale deep link explains itself here instead of rendering nothing.
    // Must stay last, and must NOT join the guard's `openNames`: a gated
    // profile that follows an unknown link still belongs on its gate screen.
    {
      path: '/:pathMatch(.*)*',
      name: 'not-found',
      component: () => import('@/pages/NotFound.vue'),
      meta: { layout: 'app' },
    },
  ],
})

// Boot and later navigations enforce the same active-profile, role and
// activation decisions, including when the app opens directly on a deep link.
export async function profileAccess(to: RouteLocationNormalized) {
  const { useProfiles } = await import('@/composables/useProfiles')
  const { useAccountStatus } = await import('@/composables/useAccountStatus')
  const profiles = useProfiles()
  if (to.name === 'profiles' && profiles.isUnlocked.value) await profiles.lockProfile()
  if (['onboarding', 'profiles', 'incompatible-data'].includes(String(to.name))) return true
  if (!profiles.isUnlocked.value) return { name: 'profiles' }

  const { loaded, status, refreshAccountStatus, isPendingGuardian, hasRole, openingsAvailable } = useAccountStatus()
  if (!loaded.value || !status.value) await refreshAccountStatus()
  const profile = profiles.activeProfile.value
  if (to.name === 'profile-handover' && profile?.management_mode !== 'adult_managed') return { name: 'home' }
  if (to.name === 'local-child-notebook' && !profile?.local_child) return { name: 'home' }
  if (to.path === '/safety/help' || to.name === 'guardian-gate') return true
  if (status.value?.reopen_after_activation) {
    await profiles.lockProfile()
    return { name: 'profiles' }
  }
  if (!status.value || isPendingGuardian.value) {
    if (profile?.local_child) {
      if (to.name === 'profile-handover' || to.name === 'local-child-notebook') return true
      return { name: 'local-child-notebook' }
    }
    return { name: 'guardian-gate' }
  }
  if (to.name === 'local-child-create' && status.value.is_minor) return { name: 'home' }
  if (to.meta.openings && !openingsAvailable.value) return { name: 'openings-unavailable' }
  if (to.meta.requiresInstructorMode) {
    const { useMode } = await import('@/composables/useMode')
    if (!useMode().isInstructorMode.value) return { name: 'home' }
    if (!hasRole('instructor')) {
      const staffRoutes = ['instructor-courses', 'instructor-inbox', 'instructor-team', 'instructor-review']
      if (!staffRoutes.includes(String(to.name))) return { name: 'instructor-courses' }
    }
  }

  if (to.meta.requiresRole && !hasRole(to.meta.requiresRole as AccountRole)) {
    return { name: 'home' }
  }

  return true
}

export type RouterNavigationErrorCode =
  | 'navigation_aborted'
  | 'navigation_cancelled'
  | 'navigation_duplicated'
  | 'navigation_failed'

const knownRouteNames = new Set(
  router
    .getRoutes()
    .map(record => record.name)
    .filter((name): name is string => typeof name === 'string'),
)

function classifyNavigationError(error: unknown): RouterNavigationErrorCode {
  if (isNavigationFailure(error, NavigationFailureType.aborted)) return 'navigation_aborted'
  if (isNavigationFailure(error, NavigationFailureType.cancelled)) return 'navigation_cancelled'
  if (isNavigationFailure(error, NavigationFailureType.duplicated)) return 'navigation_duplicated'
  return 'navigation_failed'
}

let initialNavigationError: RouterNavigationErrorCode | null = null

export function getInitialNavigationError(): RouterNavigationErrorCode | null {
  return initialNavigationError
}

export function clearInitialNavigationError(): void {
  initialNavigationError = null
}

router.onError((error, to) => {
  const code = classifyNavigationError(error)
  if (router.currentRoute.value.matched.length === 0) {
    initialNavigationError = code
  }
  const safeRoute = typeof to?.name === 'string' && knownRouteNames.has(to.name)
    ? to.name
    : 'unknown'
  console.error(`[router] navigation_error route=${safeRoute} code=${code}`)
})

router.beforeEach(async to => {
  const { useProfiles } = await import('@/composables/useProfiles')
  if (!useProfiles().initialized.value) return true // App.vue rechecks the initial route after bootstrap.
  return profileAccess(to)
})

export default router
