<script setup lang="ts">
import { useCatalogArrivals } from '@/composables/useCatalogArrivals'
import { ref, computed, onMounted, onBeforeUnmount, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { onBeforeRouteLeave, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'

const { t, locale } = useI18n()
import { useAuth } from '@/composables/useAuth'
import { useP2P } from '@/composables/useP2P'
import { useContentSync } from '@/composables/useContentSync'
import { usePlatform } from '@/composables/usePlatform'
import { useSettings } from '@/composables/useSettings'
import GoalBadge from '@/components/goals/GoalBadge.vue'
import GoalBadgePicker from '@/components/goals/GoalBadgePicker.vue'
import HomeGoalSwitcher from '@/components/goals/HomeGoalSwitcher.vue'
import { resolveGoalBadge } from '@/utils/goalBadge'
import { useGoals } from '@/composables/useGoals'
import { courseServesGoal, useHomeFocus } from '@/composables/useHomeFocus'
import { usePhoneShell } from '@/composables/usePhoneLayout'
import { useMode } from '@/composables/useMode'
import HomeQuickActions from '@/components/HomeQuickActions.vue'
import HomeArrival from '@/components/onboarding/HomeArrival.vue'
import { useArrival } from '@/composables/useArrival'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useDashboardWidgetPreferences } from '@/composables/useWidgetConfig'
import { useAutomationRules } from '@/composables/useAutomationRules'
import { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } from '@/composables/useWorkspaces'
import WelcomeBooks from '@/components/guardian/WelcomeBooks.vue'
import HomeCustomization from '@/components/settings/HomeCustomization.vue'
import { useHomeSectionOrder, type HomeSectionId } from '@/composables/useHomeSectionOrder'
import DeveloperSeedsPanel from '@/components/settings/DeveloperSeedsPanel.vue'
import type { DeveloperAccess, SeedCatalog } from '@/types'
import { AppButton, InfoTip, AppModal, MotionList } from '@/components/ui'
import WorkspaceContext from '@/components/workspaces/WorkspaceContext.vue'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { useSkillBloom } from '@/composables/useSkillBloom'
import HomeLearningCard from '@/components/course/HomeLearningCard.vue'
import HomeContinueLearning from '@/components/course/HomeContinueLearning.vue'
import { useHomeData } from '@/composables/useHomeData'
import { useCourseTimings } from '@/composables/useCourseTimings'
import { useHomeCardLayout, type HomeCardLayout } from '@/composables/useDisplayChoices'
import LearningPathView from '@/components/skills/LearningPathView.vue'
import HomeLearningTrend from '@/components/HomeLearningTrend.vue'
import { homeLearningHeadline, useHomeLearningTrend } from '@/composables/useHomeLearningTrend'
import HomePlannedSession from '@/components/hub/HomePlannedSession.vue'
import HomeInterviewCard from '@/components/interviews/HomeInterviewCard.vue'
import type {
  Course,
  DerivedSkillState,
  Enrollment,
  FullReputationAssertion,
  Goal,
  InboxItem,
  LearningPath,
  PlannerWeek,
  PublicSkillGraph,
} from '@/types'

const { invoke } = useLocalApi()
const router = useRouter()
const { displayName } = useAuth()
const { status: p2pStatus, startPolling } = useP2P()
const { startContentSync, completeContentSync, failContentSync } = useContentSync()
const { isMobilePlatform } = usePlatform()
const { goals, pathFor } = useGoals()
// Teaching impact means nothing to someone who has not taken the instructor role.
const { isInstructorMode, isGuardianMode } = useMode()
const phone = usePhoneShell()
const compactHome = computed(() => phone.value && isMobilePlatform && !isInstructorMode.value && !isGuardianMode.value)
const pickingGoal = ref(false)
const { isInstructor, isParent } = useAccountStatus()
const {
  widgetOrder: dashboardWidgetOrder,
  isWidgetEnabled: isDashboardWidgetEnabled,
  getWidgetOption: getDashboardWidgetOption,
} = useDashboardWidgetPreferences()
const { reminders: automationReminders, dismissReminder } = useAutomationRules()
const {
  loaded, courses, enrollments, reputation, usernameConflict, myGraph, derivedStates,
  confidenceLoading, confidenceUnavailable, goalPaths, guardianChildCount, instructorInboxItems, familyPlannerActivities, learningTrend: keptTrend,
  current: sameProfile,
} = useHomeData()
useCatalogArrivals(rows => { courses.value = rows })
/** Cards enter only the first time Home fills; on a return they are already there. */
const firstFill = !loaded.value

const sectionOrder = useHomeSectionOrder(dashboardWidgetOrder)
const { order: homeSections } = sectionOrder
const { arriving } = useArrival()
/** The arrival card's course: one that builds a chosen goal if there is one,
 *  and only then does the card say it does. */
const arrivalCourse = computed(() => {
  for (const goal of goals.value) {
    const course = recommendedCourses.value.find(c => c.skill_ids?.some(id => goal.goal_skill_ids.includes(id)))
    if (course) return { course, goal: goal.label }
  }
  return { course: recommendedCourses.value[0] ?? null, goal: null }
})
/** Focused Home keeps Continue learning, its goals and interviews; everything
 *  else waits, and nothing about the saved dashboard changes. Reloads and
 *  failures stay focused, so the clutter never flashes back. */
const { homeGoalId, homeFocused } = useHomeFocus()
const focusLayout = computed(() => homeFocused.value && !arriving.value && !firstSteps.value)
const showFocusToggle = computed(() =>
  focusLayout.value || (!arriving.value && !firstSteps.value && !loading.value && !loadFailed.value))
const FOCUS_SECTIONS: readonly HomeSectionId[] = ['interviews', 'hero']
const visibleSections = computed(() => focusLayout.value
  ? homeSections.value.filter(section => FOCUS_SECTIONS.includes(section)) : homeSections.value)
const showHero = computed(() => !arriving.value && !loadFailed.value && !firstSteps.value && !loading.value &&
  (focusLayout.value || isDashboardWidgetEnabled('continue_learning')))
const pairHighlights = computed(() =>
  !isMobilePlatform && !focusLayout.value && showHero.value && isDashboardWidgetEnabled('skill_progress') &&
  Math.abs(homeSections.value.indexOf('hero') - homeSections.value.indexOf('metrics')) === 1,
)

const continueLearningShowProgress = computed(() =>
  getDashboardWidgetOption('continue_learning', 'showProgressBar', true),
)

// Course lengths and progress by time, shared with every card.
const { timingFor, refresh: refreshTimings } = useCourseTimings()
// Phone only: cards side by side in a row (default) or stacked. Desktop keeps its grid.
const cardLayout = useHomeCardLayout()
const LAYOUT_CHOICES: readonly { value: HomeCardLayout, labelKey: 'dashboard.home.layout.row' | 'dashboard.home.layout.stacked' }[] = [
  { value: 'row', labelKey: 'dashboard.home.layout.row' },
  { value: 'stacked', labelKey: 'dashboard.home.layout.stacked' },
]

const upcomingHorizonDays = computed(() => {
  const raw = String(getDashboardWidgetOption('upcoming_deadlines', 'horizonDays', '7'))
  return raw === '3' || raw === '14' ? raw : '7'
})
const upcomingHorizonLabelKey = computed<'plugins.widgets.options.days3' | 'plugins.widgets.options.days7' | 'plugins.widgets.options.days14'>(() => {
  if (upcomingHorizonDays.value === '3') return 'plugins.widgets.options.days3'
  if (upcomingHorizonDays.value === '14') return 'plugins.widgets.options.days14'
  return 'plugins.widgets.options.days7'
})
const upcomingIncludeCompleted = computed(() =>
  getDashboardWidgetOption('upcoming_deadlines', 'includeCompleted', false),
)
const displayedGoals = computed(() =>
  filteredGoals.value.filter((g) => upcomingIncludeCompleted.value || !pathDone(goalPaths.value[g.id])),
)

const skillProgressDisplayStyle = computed(() =>
  getDashboardWidgetOption<string>('skill_progress', 'displayStyle', 'compact') === 'detailed'
    ? 'detailed'
    : 'compact',
)
const skillProgressShowTargets = computed(() =>
  getDashboardWidgetOption('skill_progress', 'showTargets', true),
)

const reviewInboxMaxItems = computed(() =>
  getDashboardWidgetOption('review_inbox', 'maxItems', 5),
)
const reviewInboxOnlyUnassigned = computed(() =>
  getDashboardWidgetOption('review_inbox', 'onlyUnassigned', false),
)
const filteredInboxItems = computed(() =>
  instructorInboxItems.value.filter((item) => !reviewInboxOnlyUnassigned.value || !item.reviewer_did),
)
const visibleInboxItems = computed(() =>
  filteredInboxItems.value.slice(0, Math.max(1, reviewInboxMaxItems.value)),
)

const familyPlannerHorizonDays = computed(() => {
  const raw = String(getDashboardWidgetOption('family_planner', 'horizonDays', '7'))
  return raw === '3' || raw === '14' ? Number(raw) : 7
})
const familyPlannerCompact = computed(() =>
  getDashboardWidgetOption('family_planner', 'compactMode', false),
)
const visibleFamilyActivities = computed(() => {
  const now = new Date()
  const startStr = now.toISOString().slice(0, 10)
  const end = new Date(now.getTime() + familyPlannerHorizonDays.value * 86_400_000)
  const endStr = end.toISOString().slice(0, 10)
  return familyPlannerActivities.value.filter((act) => {
    if (!act.scheduled_day) return true
    return act.scheduled_day >= startStr && act.scheduled_day <= endStr
  })
})

const remindersShowCompleted = computed(() =>
  getDashboardWidgetOption('automation_reminders', 'showCompleted', false),
)
const remindersMaxItems = computed(() =>
  getDashboardWidgetOption('automation_reminders', 'maxItems', 4),
)
const visibleAutomationReminders = computed(() =>
  automationReminders.value
    .filter((r) => remindersShowCompleted.value || !r.completed)
    .slice(0, Math.max(1, remindersMaxItems.value)),
)
const {
  activeWorkspaceId,
  activeWorkspace,
  switchWorkspace,
  includesCourse,
  includesGoal,
} = useWorkspaces()
const workspaceActionError = ref<string | null>(null)
const showCustomizeHome = ref(false)
const showSamples = ref(false)
const samplesAvailable = ref(false)
const loadFailed = ref(false)
const firstSteps = computed(() => !loadFailed.value && !loading.value && !activeWorkspace.value && !courses.value.length && !enrollments.value.length && !goals.value.length)

async function refreshSamples() {
  const updated = await invoke<Course[]>('list_courses').catch(() => null)
  if (updated && sameProfile()) courses.value = updated
}

const loading = ref(!loaded.value)
/** A refresh failed while Home still shows what it last read. */
const refreshFailed = ref(false)
const learningTrend = useHomeLearningTrend(enrollments, computed(() =>
  !loading.value && !loadFailed.value && isDashboardWidgetEnabled('skill_progress'),
), keptTrend)

const metricsExpanded = ref(false)
// Whether the paired highlights really sit side by side: the grid's own
// viewport and container queries decide, so read its columns back.
const homeSectionsGrid = ref<HTMLElement | null>(null)
const highlightsSideBySide = ref(false)
function measurePairing() {
  const grid = homeSectionsGrid.value
  highlightsSideBySide.value = !!grid && getComputedStyle(grid).gridTemplateColumns.trim().split(/\s+/).length > 1
}
const pairingObserver = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measurePairing)
watch(homeSectionsGrid, (grid, previous) => {
  if (previous) pairingObserver?.unobserve(previous)
  if (grid) pairingObserver?.observe(grid)
  measurePairing()
}, { flush: 'post' })
watch(pairHighlights, measurePairing, { flush: 'post' })
onMounted(() => window.addEventListener('resize', measurePairing))
onBeforeUnmount(() => {
  window.removeEventListener('resize', measurePairing)
  pairingObserver?.disconnect()
})

// Beside an expanded metrics panel, Continue learning uses the height for three courses.
const continueLearningPageSize = computed(() =>
  pairHighlights.value && highlightsSideBySide.value && metricsExpanded.value ? 3 : 1,
)
const headline = computed(() => homeLearningHeadline(learningTrend.value, locale.value))
const miniBars = computed(() => {
  if (!learningTrend.value || learningTrend.value.unavailable) return []
  const values = learningTrend.value.recent.map(day => day.minutes)
  const max = Math.max(1, ...values.map(minutes => minutes ?? 0))
  return values.map(minutes => minutes === null ? null : `max(2px, ${minutes / max * 100}%)`)
})

// ── Reputation + skill graph + goals (Option C cockpit) ──────────
/** Per-skill Bloom steps for the goal cards and skill chips, from the shared atlas. */
const bloom = useSkillBloom()
const graphExpanded = ref(false)
watch(
  skillProgressDisplayStyle,
  (style) => {
    if (style === 'detailed') graphExpanded.value = true
  },
  { immediate: true },
)

// Goal detail modal — clicking a goal card on the dashboard opens its
// learning path in place rather than navigating away.
const selectedGoalId = ref<string | null>(null)
const selectedGoal = computed(() => goals.value.find(goal => goal.id === selectedGoalId.value))
onBeforeRouteLeave(() => { selectedGoalId.value = null })
function openGoalModal(g: Goal) {
  selectedGoalId.value = g.id
}

const teachingImpact = computed(() =>
  Math.round(reputation.value.filter((a) => a.role === 'instructor').reduce((s, a) => s + a.score, 0)),
)
const learningImpact = computed(() =>
  Math.round(reputation.value.filter((a) => a.role === 'learner').reduce((s, a) => s + a.score, 0)),
)
const avgConfidence = computed(() => {
  const evidence = derivedStates.value.filter(state => state.active_evidence_count > 0)
  if (evidence.length === 0) return null
  return Math.round((evidence.reduce((sum, state) => sum + state.confidence, 0) / evidence.length) * 100)
})
const confidenceLabel = computed(() => avgConfidence.value === null ? '—'
  : new Intl.NumberFormat(locale.value, { style: 'percent' }).format(avgConfidence.value / 100))
const skillsProven = computed(() => myGraph.value?.nodes.length ?? 0)

function pathNext(p: LearningPath | undefined): string | null {
  return p?.steps.find((s) => s.status === 'available')?.name ?? null
}
/** Only a loaded path with every step earned is ready; a missing one is still loading. */
function pathDone(p: LearningPath | undefined): boolean {
  return !!p && p.total > 0 && p.earned_count === p.total
}

async function loadCockpit() {
  await useSettings().initialize()
  let unavailable = false
  const [rep, graph, did] = await Promise.all([
    invoke<FullReputationAssertion[]>('get_reputation', { query: {} }).catch(() => []),
    invoke<PublicSkillGraph>('get_my_skill_graph').catch(() => null),
    invoke<string | null>('get_local_did').catch(() => { unavailable = true; return null }),
  ])
  if (!sameProfile()) return
  reputation.value = rep
  myGraph.value = graph
  const states = did
    ? await invoke<DerivedSkillState[]>('list_derived_states', { subjectDid: did }).catch(() => {
      unavailable = true
      return []
    })
    : []
  if (!sameProfile()) return
  derivedStates.value = states
  confidenceUnavailable.value = unavailable
  confidenceLoading.value = false
  // The conflict check goes over the network; goal paths are local and
  // should not wait behind it.
  const paths = loadGoalPaths()
  const conflict = await invoke<{ username: string; winner_did: string } | null>(
    'check_my_username_conflict',
  ).catch(() => null)
  if (sameProfile()) usernameConflict.value = conflict
  await paths
}

async function loadGoalPaths() {
  const entries = await Promise.all(
    goals.value.map(async (t) => [t.id, await pathFor(t).catch(() => null)] as const),
  )
  if (!sameProfile()) return
  const map: Record<string, LearningPath> = {}
  for (const [id, p] of entries) if (p) map[id] = p
  goalPaths.value = map
}

// Goals load and change independently of this page; a goal added or
// re-created after mount would otherwise have no path, and read as done.
watch(
  () => goals.value.map((g) => g.id).join(),
  () => void loadGoalPaths(),
)

// Diagnostic log viewer (for iOS debugging). Dev-only — never shown in
// production/alpha builds.
const isDev = import.meta.env.DEV
const showDiag = ref(false)
const diagLog = ref<string | null>(null)
async function readDiagLog() {
  try {
    diagLog.value = await invoke<string>('read_diag_log')
  } catch (e) {
    diagLog.value = `ERROR: ${e}`
  }
  showDiag.value = true
}

// Time-based greeting
const greeting = ref('')
onMounted(() => {
  const hour = new Date().getHours()
  if (hour < 12) greeting.value = t('dashboard.home.greeting.morning')
  else if (hour < 18) greeting.value = t('dashboard.home.greeting.afternoon')
  else greeting.value = t('dashboard.home.greeting.evening')
})

// The app shell starts the node for every unlocked profile; Home only
// keeps its status fresh.
onMounted(() => {
  startPolling(15000)
})

// Load the reputation / skill-graph / targets cockpit (non-blocking).
onMounted(() => {
  loadCockpit().catch(() => {})
  if (isInstructor.value) {
    void invoke<InboxItem[]>('instructor_inbox')
      .catch((): InboxItem[] => [])
      .then((items) => { if (sameProfile()) instructorInboxItems.value = items })
  }
  if (isParent?.value) {
    void invoke<{ role: string }[]>('guardian_list_links')
      .catch((): { role: string }[] => [])
      .then((links) => {
        if (sameProfile()) guardianChildCount.value = links.filter((l) => l.role === 'guardian').length
      })
    const today = new Date().toISOString().slice(0, 10)
    void invoke<PlannerWeek>('family_planner_week', { start: today })
      .catch(() => null)
      .then((week) => {
        if (sameProfile()) familyPlannerActivities.value = [...(week?.activities ?? []), ...(week?.carry_over ?? [])]
      })
  }
})

const firstName = computed(() => {
  if (!displayName.value) return ''
  return displayName.value.split(' ')[0] || ''
})

// Split non-enrolled courses into tutorials and full courses, filtered by active private workspace.
const filteredGoals = computed(() =>
  goals.value.filter((g) => includesGoal(g.id)),
)
/** The goal Continue learning is narrowed to. A goal outside the active
 *  workspace, or since removed, reads as every goal. */
const homeGoal = computed(() => filteredGoals.value.find(goal => goal.id === homeGoalId.value) ?? null)
const homeGoalChoice = computed({
  get: () => homeGoal.value?.id ?? null,
  set: (id: string | null) => { homeGoalId.value = id },
})
const homeGoalPath = computed(() => homeGoal.value ? goalPaths.value[homeGoal.value.id] : undefined)
function servesHomeGoal(course: Course): boolean {
  return !homeGoal.value || courseServesGoal(course, homeGoal.value, homeGoalPath.value)
}
const enrolledCourseIds = computed(() => new Set(enrollments.value.map(e => e.course_id)))
const filteredNonTutorialCourses = computed(() =>
  courses.value.filter(c => c.kind !== 'tutorial' && includesCourse(c.id))
)
const recommendedCourses = computed(() =>
  filteredNonTutorialCourses.value.filter(c => !enrolledCourseIds.value.has(c.id))
)
const tutorials = computed(() =>
  courses.value.filter(c => c.kind === 'tutorial' && includesCourse(c.id))
)

/** Each course's most recently active enrolment (`list_enrollments` order). */
const enrollmentByCourse = computed(() => {
  const map = new Map<string, { enrollment: Enrollment, rank: number }>()
  enrollments.value.forEach((enrollment, rank) => {
    if (!map.has(enrollment.course_id)) map.set(enrollment.course_id, { enrollment, rank })
  })
  return map
})
/** Courses and tutorials the learner is taking come first, most recent first. */
function inProgressFirst(list: Course[]): Course[] {
  const taking = (id: string) => {
    const found = enrollmentByCourse.value.get(id)
    return found && found.enrollment.status === 'active' && !found.enrollment.completed_at ? found.rank : null
  }
  const active = list.filter(c => taking(c.id) !== null).sort((a, b) => taking(a.id)! - taking(b.id)!)
  return [...active, ...list.filter(c => taking(c.id) === null)]
}
const courseItems = computed(() => inProgressFirst(filteredNonTutorialCourses.value))
const tutorialItems = computed(() => inProgressFirst(tutorials.value))
const enrollmentFor = (courseId: string) => enrollmentByCourse.value.get(courseId)?.enrollment ?? null

const workspaceTotalCount = computed(() => {
  const uniqueCourseIds = new Set([
    ...courses.value.map((c) => c.id),
    ...enrollments.value.map((e) => e.course_id),
  ])
  return uniqueCourseIds.size + goals.value.length
})

const workspaceShownCount = computed(() => {
  const uniqueCourseIds = new Set([
    ...courses.value.map((c) => c.id),
    ...enrollments.value.map((e) => e.course_id),
  ])
  let shownCourses = 0
  for (const id of uniqueCourseIds) {
    if (includesCourse(id)) shownCourses++
  }
  return shownCourses + filteredGoals.value.length
})

watch(activeWorkspaceId, () => {
  workspaceActionError.value = null
  if (selectedGoal.value && !includesGoal(selectedGoal.value.id)) {
    selectedGoalId.value = null
  }
  if (!homeGoal.value) homeGoalId.value = null
})

async function showAllLearning() {
  workspaceActionError.value = null
  try {
    await switchWorkspace(ALL_LEARNING_WORKSPACE_ID)
  } catch {
    workspaceActionError.value = t('settings.workspaces.actionError')
  }
}

const resumeSlides = computed(() => {
  const courseById = new Map(courses.value.map(course => [course.id, course]))
  return [...enrollmentByCourse.value.values()].flatMap(({ enrollment }) => {
    const course = courseById.get(enrollment.course_id)
    if (!course || !includesCourse(course.id) || enrollment.status !== 'active' || enrollment.completed_at) return []
    const resolved = timingFor(course.id)?.progress
    const progress = resolved?.enrollment_id === enrollment.id ? resolved : null
    if (progress?.completed || !(progress?.started || enrollment.last_element_id || enrollment.last_activity_at)) return []
    return [{ course, progress, activityAt: enrollment.last_activity_at ?? null }]
  })
})

const goalSlides = computed(() => resumeSlides.value.filter(slide => servesHomeGoal(slide.course)))

/** The first course not yet started that serves the chosen goal. */
const goalCourse = computed(() => homeGoal.value ? recommendedCourses.value.find(servesHomeGoal) ?? null : null)
/** Continue learning itself leads to the goal's path, so the line above it would only repeat that. */
const heroShowsPath = computed(() => goalSlides.value.length === 0 && !goalCourse.value)

interface HeroAction { eyebrow: string, title: string, cta: string, run: () => void }
/** With a goal chosen and nothing of it started: its next course, else its path. */
const goalAction = computed<HeroAction | null>(() => {
  const goal = homeGoal.value
  if (!goal) return null
  const course = goalCourse.value
  if (course) {
    return {
      eyebrow: t('dashboard.home.hero.recommendedEyebrow'),
      title: course.title,
      cta: t('dashboard.home.hero.recommendedCta'),
      run: () => void router.push(`/courses/${course.id}`),
    }
  }
  const skill = pathNext(homeGoalPath.value)
  return {
    eyebrow: pathDone(homeGoalPath.value) ? t('dashboard.home.goals.ready') : t('dashboard.home.hero.pathEyebrow'),
    title: skill ? t('dashboard.home.hero.pathTitle', { skill }) : goal.label,
    cta: t('dashboard.home.goals.viewPath'),
    run: () => openGoalModal(goal),
  }
})

const defaultAction = computed(() => {
  if (goals.value.length === 0) {
    return {
      eyebrow: t('dashboard.home.hero.startEyebrow'),
      title: t('dashboard.home.hero.startTitle'),
      cta: t('dashboard.home.hero.startCta'),
      to: '/skills',
    }
  }
  const next = recommendedCourses.value[0]
  if (next) {
    return {
      eyebrow: t('dashboard.home.hero.recommendedEyebrow'),
      title: next.title,
      cta: t('dashboard.home.hero.recommendedCta'),
      to: `/courses/${next.id}`,
    }
  }
  // With no courses on this device, "browse courses" leads to an empty page.
  // Point at the next skill on a goal path instead.
  const nextSkill = (courses.value.length === 0 || activeWorkspace.value !== null)
    ? filteredGoals.value.map((g) => pathNext(goalPaths.value[g.id])).find((n) => n !== null)
    : null
  if (nextSkill) {
    return {
      eyebrow: t('dashboard.home.hero.pathEyebrow'),
      title: t('dashboard.home.hero.pathTitle', { skill: nextSkill }),
      cta: t('dashboard.home.hero.pathCta'),
      to: '/goals',
    }
  }
  return {
    eyebrow: t('dashboard.home.hero.exploreEyebrow'),
    title: t('dashboard.home.hero.exploreTitle'),
    cta: t('dashboard.home.hero.exploreCta'),
    to: '/courses',
  }
})

const heroAction = computed<HeroAction>(() => {
  if (goalAction.value) return goalAction.value
  const { to, ...copy } = defaultAction.value
  return { ...copy, run: () => void router.push(to) }
})

onMounted(loadHome)
async function loadHome() {
  loading.value = !loaded.value
  loadFailed.value = false
  refreshFailed.value = false
  try {
    const syncStartedAt = performance.now()
    startContentSync()

    const coursesBeforeSync = await invoke<Course[]>('list_courses').catch(() => null)
    const beforeCount = coursesBeforeSync?.length ?? 0
    // On a return, what is on this device shows before the catalog is asked.
    if (loaded.value) {
      const enrolled = await invoke<Enrollment[]>('list_enrollments').catch(() => null)
      if (!sameProfile()) return
      if (coursesBeforeSync) courses.value = coursesBeforeSync
      if (enrolled) enrollments.value = enrolled
      void refreshTimings()
    }

    const hydrated = await invoke<number>('hydrate_catalog_courses', { limit: 200 }).catch((e) => {
      console.warn('Catalog hydration skipped on Home:', e)
      return 0
    })

    const [allCourses, allEnrollments] = await Promise.all([
      invoke<Course[]>('list_courses'),
      invoke<Enrollment[]>('list_enrollments'),
    ])
    if (!sameProfile()) return
    courses.value = allCourses
    enrollments.value = allEnrollments
    await refreshTimings()
    if (!sameProfile()) return
    loaded.value = true

    if (!allCourses.length && !allEnrollments.length) {
      // Published alphas have the test-data picker too, but only development
      // builds mention it outside Settings.
      void invoke<DeveloperAccess>('developer_access').then(async access => {
        if (!access.tools) return
        const catalog = await invoke<SeedCatalog>('dev_seed_catalog')
        samplesAvailable.value = catalog.enabled && catalog.resources.some(r => r.category === 'Courses' && !r.installed)
      }).catch(() => { samplesAvailable.value = false })
    }

    completeContentSync({
      hydrated,
      beforeCourses: beforeCount,
      afterCourses: allCourses.length,
      durationMs: Math.round(performance.now() - syncStartedAt),
    })
  } catch (e) {
    if (!sameProfile()) return
    if (loaded.value) refreshFailed.value = true
    else loadFailed.value = true
    failContentSync(String(e))
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div>
    <HomeArrival
      v-if="arriving && !loading"
      :name="firstName"
      :goal="arrivalCourse.goal"
      :course="arrivalCourse.course"
      :can-teach="isInstructor"
    />
    <!-- Greeting -->
    <div v-if="!arriving" :class="{ 'home-header--phone': compactHome }" class="home-header mb-6 flex items-start justify-between gap-3">
      <div v-if="!compactHome || !focusLayout" class="min-w-0 flex-1">
        <h1 class="home-greeting">
          {{ greeting }}{{ firstName ? `, ${firstName}` : '' }}
        </h1>
        <p class="mt-1 text-sm text-muted-foreground">
          {{ p2pStatus?.is_running ? t('network.appOnline') : p2pStatus != null ? t('network.appOffline') : t('network.appStarting') }}
        </p>
      </div>
      <div v-if="!focusLayout" class="flex shrink-0 items-center gap-2">
        <HomeQuickActions :teaching="isInstructorMode" :compact="compactHome" />
        <button
          type="button"
          class="pressable grid size-11 place-items-center rounded-xl border border-border bg-card text-muted-foreground hover:bg-muted hover:text-foreground md:size-10"
          :aria-label="$t('settings.dashboard.customizeButton')"
          :title="$t('settings.dashboard.customizeButton')"
          aria-haspopup="dialog"
          data-testid="home-customize-btn"
          @click="showCustomizeHome = true"
        >
          <svg class="size-[1.125rem]" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10.3 4.3c.4-1.8 2.9-1.8 3.4 0a1.7 1.7 0 0 0 2.6 1.1c1.5-.9 3.3.8 2.4 2.4a1.7 1.7 0 0 0 1 2.5c1.9.5 1.9 3 0 3.4a1.7 1.7 0 0 0-1 2.6c.9 1.5-.9 3.3-2.4 2.4a1.7 1.7 0 0 0-2.6 1c-.5 1.9-3 1.9-3.4 0a1.7 1.7 0 0 0-2.6-1c-1.5.9-3.3-.9-2.4-2.4a1.7 1.7 0 0 0-1-2.6c-1.9-.4-1.9-2.9 0-3.4a1.7 1.7 0 0 0 1-2.5c-.9-1.6.9-3.3 2.4-2.4a1.7 1.7 0 0 0 2.6-1.1z" /><circle cx="12" cy="12" r="3" /></svg>
        </button>
      </div>
      <button
        v-if="compactHome && showHero"
        type="button"
        class="home-goal-trigger pressable *:pointer-events-none"
        aria-haspopup="dialog"
        :aria-expanded="pickingGoal"
        data-testid="home-goal-trigger"
        @click="pickingGoal = true"
      >
        <svg class="size-5 shrink-0" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
          <circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="5"/><circle cx="12" cy="12" r="1"/>
        </svg>
        <span class="truncate">{{ homeGoal?.label ?? t(filteredGoals.length ? 'dashboard.home.goals.all' : 'dashboard.home.goals.add') }}</span>
        <svg class="size-4 shrink-0" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m6 9 6 6 6-6"/></svg>
      </button>
      <button
        v-if="showFocusToggle"
        type="button"
        role="switch"
        class="home-focus pressable *:pointer-events-none"
        :aria-checked="homeFocused"
        :aria-label="t('dashboard.home.hero.focusCta')"
        data-testid="home-focus"
        @click="homeFocused = !homeFocused"
      >
        <svg class="size-[1.125rem] shrink-0" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="12" cy="12" r="3" /><path d="M4 9V6a2 2 0 0 1 2-2h3m6 0h3a2 2 0 0 1 2 2v3m0 6v3a2 2 0 0 1-2 2h-3m-6 0H6a2 2 0 0 1-2-2v-3" /></svg>
        <span class="min-w-0 flex-1 text-start">{{ t(compactHome ? 'learn.personalization.tabFocus' : 'dashboard.home.hero.focusCta') }}</span>
        <span class="home-focus__track" aria-hidden="true"><span class="home-focus__thumb" /></span>
      </button>
    </div>

    <AppModal v-if="compactHome" :open="pickingGoal" phone-sheet :title="t('dashboard.home.goals.choose')" @close="pickingGoal = false">
      <HomeGoalSwitcher
        v-model="homeGoalChoice"
        :goals="filteredGoals"
        stacked
        @chosen="pickingGoal = false"
        @add="pickingGoal = false; router.push({ path: '/goals', query: { add: '1' } })"
      />
    </AppModal>
    <WorkspaceContext
      :shown="workspaceShownCount"
      :total="workspaceTotalCount"
    />
    <p v-if="workspaceActionError" role="alert" class="mb-4 text-xs text-destructive">
      {{ workspaceActionError }}
    </p>

    <template v-if="showHero && filteredGoals.length > 0">
      <HomeGoalSwitcher v-if="!compactHome" v-model="homeGoalChoice" :goals="filteredGoals" @add="router.push({ path: '/goals', query: { add: '1' } })" />
      <div v-if="homeGoal && !heroShowsPath" class="home-goal-next" data-testid="home-goal-next">
        <span class="min-w-0" aria-live="polite">
          <template v-if="pathNext(homeGoalPath)">{{ t('dashboard.home.goals.next', { name: pathNext(homeGoalPath) }) }}</template>
          <template v-else-if="pathDone(homeGoalPath)">{{ t('dashboard.home.goals.ready') }}</template>
        </span>
        <button type="button" class="home-goal-path pressable" data-testid="home-goal-path" @click="openGoalModal(homeGoal)">
          {{ t('dashboard.home.goals.viewPath') }}
          <span aria-hidden="true" class="inline-block rtl:-scale-x-100">→</span>
        </button>
      </div>
    </template>

    <!-- Username conflict banner (deterministic registry loser) -->
    <div
      v-if="usernameConflict"
      class="mb-6 rounded-xl border border-warning/40 bg-warning/10 px-4 py-3 text-sm"
    >
      <span class="font-semibold text-foreground">{{ $t('dashboard.home.conflict.held', { name: usernameConflict.username }) }}</span>
      <span class="text-muted-foreground">
        {{ $t('dashboard.home.conflict.explain') }}
      </span>
      <button class="ms-1 font-medium text-primary hover:underline" @click="router.push('/settings/account')">
        {{ $t('dashboard.home.conflict.pick') }}
      </button>
    </div>

    <div v-if="loadFailed || refreshFailed" role="alert" class="mb-4">
      {{ t('settings.workspaces.loadItemsError') }}
      <AppButton @click="loadHome">{{ t('common.actions.retry') }}</AppButton>
    </div>
    <section v-if="firstSteps && !arriving" class="mx-auto mb-8 max-w-2xl py-4 text-center">
      <WelcomeBooks />
      <h2 class="mb-5 text-2xl font-bold">{{ t('dashboard.home.hero.startTitle') }}</h2>
      <div class="flex flex-wrap justify-center gap-3">
        <AppButton @click="router.push('/skills')">{{ t('dashboard.home.hero.startCta') }}</AppButton>
        <AppButton v-if="samplesAvailable" variant="outline" data-testid="home-add-samples" @click="showSamples = true">
          {{ t('settings.dashboard.addSamples') }}
        </AppButton>
      </div>
    </section>

    <div class="home-dashboard">
    <div ref="homeSectionsGrid" class="home-sections" :class="{ 'home-sections--paired': pairHighlights, 'home-sections--focus': focusLayout }">
      <template v-for="section in visibleSections" :key="section">
      <!-- An interview to join or an invitation to answer -->
      <div
        v-if="section === 'interviews' && isDashboardWidgetEnabled('upcoming_deadlines')"
        data-testid="home-widget-interviews"
      >
        <HomeInterviewCard />
        <HomePlannedSession v-if="compactHome && isInstructor" />
      </div>

      <section
        v-if="section === 'hero' && showHero"
        class="home-highlight home-panel highlight-fill mb-6"
        data-testid="home-widget-hero"
        aria-labelledby="home-continue-heading"
      >
        <HomeContinueLearning
          :key="`${activeWorkspaceId}:${homeGoal?.id ?? ''}`"
          :slides="goalSlides"
          :show-progress="continueLearningShowProgress"
          :page-size="continueLearningPageSize"
        >
          <div class="home-hero">
            <p class="text-xs font-medium text-muted-foreground">{{ heroAction.eyebrow }}</p>
            <h3 class="font-semibold">{{ heroAction.title }}</h3>
            <AppButton type="button" class="home-hero-cta" @click="heroAction.run()">{{ heroAction.cta }}</AppButton>
          </div>
        </HomeContinueLearning>
      </section>

      <section
        v-if="section === 'metrics' && !arriving && isDashboardWidgetEnabled('skill_progress')"
        class="home-highlight home-panel mb-6"
        :data-display-style="skillProgressDisplayStyle"
        data-testid="home-widget-skill_progress"
        aria-labelledby="home-metrics-heading"
      >
        <div class="flex flex-wrap items-center justify-between gap-x-2">
          <h2 id="home-metrics-heading" class="home-panel-heading">{{ t('dashboard.home.metrics.title') }}</h2>
          <button
            type="button"
            class="metrics-details-button pressable"
            aria-controls="home-metrics-details"
            :aria-expanded="metricsExpanded"
            @click="metricsExpanded = !metricsExpanded"
          >
            {{ t('dashboard.home.metrics.details') }}
            <svg aria-hidden="true" class="size-4" :class="{ 'rotate-180': metricsExpanded }" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m6 9 6 6 6-6" /></svg>
          </button>
        </div>
        <dl class="metrics-headlines">
          <div>
            <dt>{{ t('dashboard.home.stats.confidence') }}</dt>
            <dd>
              <div class="confidence-ring" data-testid="home-confidence">
                <svg viewBox="0 0 78 78" aria-hidden="true">
                  <circle class="confidence-track" cx="39" cy="39" r="35" />
                  <circle
                    v-if="avgConfidence !== null && avgConfidence > 0"
                    class="confidence-fill"
                    cx="39" cy="39" r="35" pathLength="100"
                    :stroke-dasharray="`${avgConfidence} 100`"
                  />
                </svg>
                <strong>{{ confidenceLabel }}</strong>
              </div>
            </dd>
          </div>
          <div>
            <dt>{{ t('dashboard.home.metrics.lastWeekEstimate') }}</dt>
            <dd><strong data-testid="home-weekly-estimate">{{ headline.total }}</strong></dd>
          </div>
          <div>
            <dt>{{ t('dashboard.home.metrics.skillsEarned') }}</dt>
            <dd><strong>{{ myGraph ? new Intl.NumberFormat(locale).format(skillsProven) : '—' }}</strong></dd>
          </div>
        </dl>
        <div class="metrics-footer" data-testid="home-metrics-footer">
          <span>{{ headline.delta
            ? t('dashboard.home.metrics.change', { change: headline.delta })
            : headline.partial ? t('dashboard.home.metrics.partialEstimate')
            : t('dashboard.home.metrics.noComparison') }}</span>
          <div v-if="miniBars.length" class="metrics-bars" aria-hidden="true">
            <span v-for="(height, index) in miniBars" :key="index" :class="{ 'metrics-bar-missing': height === null }" :style="{ height: height ?? '2px' }" />
          </div>
        </div>
        <div v-show="metricsExpanded" id="home-metrics-details" class="space-y-3">
          <div class="space-y-1">
            <h3 class="text-sm font-semibold">{{ t('dashboard.home.metrics.confidenceTitle') }}</h3>
            <p class="text-xs text-muted-foreground">
              {{ confidenceLoading ? t('common.actions.loading')
                : confidenceUnavailable ? t('dashboard.home.metrics.confidenceUnavailable')
                : avgConfidence === null ? t('dashboard.home.metrics.noEvidence')
                : t('dashboard.home.metrics.evidenceExplanation') }}
            </p>
            <RouterLink :to="{ path: '/skills', query: { tab: 'skills' } }" class="home-evidence-link">
              {{ t('dashboard.home.metrics.reviewEvidence') }}
              <span aria-hidden="true" class="inline-block rtl:-scale-x-100">→</span>
            </RouterLink>
          </div>
        <div class="stat-grid">
          <div class="stat-card">
            <button type="button" class="stat-action pressable" @click="router.push('/reputation')">
              <span class="stat-head">
                <span aria-hidden="true" class="stat-icon stat-icon--learning">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path stroke-linecap="round" stroke-linejoin="round" d="M12 6.5C10.5 5.5 8.5 5 6.5 5 5.5 5 4.7 5.1 4 5.3v12.4c.7-.2 1.5-.3 2.5-.3 2 0 4 .5 5.5 1.5m0-13.4c1.5-1 3.5-1.5 5.5-1.5 1 0 1.8.1 2.5.3v12.4c-.7-.2-1.5-.3-2.5-.3-2 0-4 .5-5.5 1.5m0-13.4V19.9"/></svg>
                </span>
                <span class="stat-label">{{ $t('dashboard.home.stats.learning') }}</span>
              </span>
              <span class="stat-value">{{ learningImpact }}</span>
            </button>
            <InfoTip
              class="stat-tip"
              :label="$t('dashboard.home.stats.learningTipLabel')"
              :text="$t('dashboard.home.stats.learningTipText')"
            />
          </div>
          <div v-if="isInstructor" class="stat-card">
            <button type="button" class="stat-action pressable" @click="router.push('/reputation')">
              <span class="stat-head">
                <span aria-hidden="true" class="stat-icon stat-icon--teaching">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path stroke-linecap="round" stroke-linejoin="round" d="M12 14l9-5-9-5-9 5 9 5z"/><path stroke-linecap="round" stroke-linejoin="round" d="M12 14l6.16-3.42A12 12 0 0112 21a12 12 0 01-6.16-10.42L12 14z"/></svg>
                </span>
                <span class="stat-label">{{ $t('dashboard.home.stats.teaching') }}</span>
              </span>
              <span class="stat-value">{{ teachingImpact }}</span>
            </button>
            <InfoTip
              class="stat-tip"
              :label="$t('dashboard.home.stats.teachingTipLabel')"
              :text="$t('dashboard.home.stats.teachingTipText')"
            />
          </div>
        </div>
        <div class="home-trend">
          <HomeLearningTrend :trend="learningTrend" />
        </div>
        </div>
      </section>

      <!-- ═══ Goals rail (upcoming_deadlines) ═══ -->
      <section
        v-if="section === 'goals' && isDashboardWidgetEnabled('upcoming_deadlines')"
        class="mb-8"
        data-testid="home-widget-upcoming_deadlines"
      >
      <div class="mb-3 flex items-center justify-between">
        <div class="flex items-center gap-2">
          <h2 class="text-base font-semibold text-foreground">{{ $t('dashboard.home.goals.title') }}</h2>
          <span v-if="displayedGoals.length" class="text-xs text-muted-foreground">{{ displayedGoals.length }}</span>
          <span
            data-testid="home-upcoming-horizon"
            class="rounded-full border border-border bg-muted/50 px-2 py-0.5 text-[10px] font-medium text-muted-foreground"
          >
            {{ $t(upcomingHorizonLabelKey) }}
          </span>
        </div>
        <button class="sb-view-all text-xs text-primary hover:underline" @click="router.push('/goals')">
          {{ $t('dashboard.home.goals.viewAll') }}
        </button>
      </div>

      <div
        v-if="activeWorkspace && filteredGoals.length === 0 && goals.length > 0"
        data-testid="home-goals-workspace-empty"
        class="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-dashed border-border bg-card/60 px-4 py-3 text-xs text-muted-foreground"
      >
        <span>{{ $t('settings.workspaces.filteredEmptyGoalsTitle', { workspace: activeWorkspace.name }) }}</span>
        <AppButton variant="outline" size="xs" data-testid="home-goals-show-all" @click="showAllLearning">
          {{ $t('settings.workspaces.switchAllLearning') }}
        </AppButton>
      </div>

      <MotionList
        :appear="firstFill"
        class="-mx-4 flex gap-4 overflow-x-auto px-4 pb-2 scrollbar-thin sm:mx-0 sm:px-0"
      >
        <!-- goal cards -->
        <button
          v-for="t in displayedGoals"
          :key="t.id"
          class="goal-card pressable group *:pointer-events-none"
          @click="openGoalModal(t)"
        >
          <GoalBadge :badge="resolveGoalBadge(t.id, t.badge)" class="size-14 shrink-0" />
          <span class="block min-w-0 flex-1 text-start">
            <span class="descender-room block truncate text-sm font-medium text-foreground group-hover:text-primary">
              {{ t.label }}
            </span>
            <!-- Progress: the goal skill's Bloom steps, and how many of its path's skills are earned. -->
            <template v-if="t.goal_skill_ids[0] && bloom.known(t.goal_skill_ids[0])">
              <span class="mt-0.5 block truncate text-[11px] text-muted-foreground">
                {{ t.goal_skill_ids.length > 1
                  ? $t('goals.index.goalSkillMore', { name: bloom.name(t.goal_skill_ids[0]), count: t.goal_skill_ids.length - 1 })
                  : $t('goals.index.goalSkill', { name: bloom.name(t.goal_skill_ids[0]) }) }}
              </span>
              <BloomSteps class="mt-2" size="sm" aim-marker="highlight" :earned="bloom.earned(t.goal_skill_ids[0])" :aim="bloom.aim(t.goal_skill_ids[0])" />
            </template>
            <span class="mt-1 block truncate text-xs text-muted-foreground">
              {{ $t('dashboard.home.goals.progress', { earned: goalPaths[t.id]?.earned_count ?? 0, total: goalPaths[t.id]?.total ?? t.goal_skill_ids.length }) }}
            </span>
            <span v-if="pathNext(goalPaths[t.id])" class="mt-0.5 block truncate text-xs text-primary">
              {{ $t('dashboard.home.goals.next', { name: pathNext(goalPaths[t.id]) }) }}
            </span>
            <span v-else-if="pathDone(goalPaths[t.id])" class="mt-0.5 block truncate text-xs text-success-text">
              {{ $t('dashboard.home.goals.ready') }}
            </span>
          </span>
        </button>

        <!-- add goal -->
        <button key="add-goal" class="goal-card goal-card--add pressable" @click="router.push({ path: '/goals', query: { add: '1' } })">
          <span class="text-2xl leading-none text-muted-foreground">+</span>
          <span class="text-sm font-medium text-muted-foreground">{{ $t('dashboard.home.goals.add') }}</span>
        </button>

        <!-- trailing gap: WebKit drops a scroll container's right padding -->
        <div key="trailing-gap" class="w-4 shrink-0 sm:hidden" aria-hidden="true" />
      </MotionList>
    </section>

    <!-- ═══ Skill graph summary (collapsible) ═══ -->
    <section
      v-if="section === 'skill_graph' && isDashboardWidgetEnabled('skill_progress')"
      data-testid="home-widget-skill-graph"
      class="mb-8"
    >
      <div class="card overflow-hidden">
        <button
          class="flex w-full items-center justify-between p-4 text-start"
          @click="graphExpanded = !graphExpanded"
        >
          <span class="text-base font-semibold text-foreground">{{ $t('dashboard.home.graph.title') }}</span>
          <span class="text-xs text-muted-foreground">{{ graphExpanded ? $t('dashboard.home.graph.hide') : $t('dashboard.home.graph.expand') }}</span>
        </button>
        <div v-if="graphExpanded" class="border-t border-border p-4">
          <div v-if="skillsProven === 0" class="text-sm text-muted-foreground">
            {{ $t('dashboard.home.graph.empty') }}
          </div>
          <div v-else class="flex flex-wrap gap-2">
            <button
              v-for="n in myGraph?.nodes ?? []"
              :key="n.id"
              class="graph-chip pressable"
              :class="{ 'graph-chip--teaching': n.teaching, 'graph-chip--private': !n.public }"
              @click="router.push(`/skills/${n.id}`)"
            >
              <span class="graph-chip__name">{{ n.name }}</span>
              <BloomSteps
                class="ms-1"
                :size="skillProgressDisplayStyle === 'detailed' ? 'md' : 'sm'"
                :data-testid="skillProgressDisplayStyle === 'detailed' ? 'home-skill-bloom-detail' : undefined"
                :earned="bloom.earned(n.id)"
                :aim="bloom.aim(n.id)"
              />
            </button>
          </div>
          <div
            v-if="skillProgressShowTargets && filteredGoals.length > 0"
            data-testid="home-skill-targets"
            class="mt-3 text-xs text-muted-foreground"
          >
            {{ $t('dashboard.home.goals.title') }}: {{ filteredGoals.length }}
          </div>
          <div class="mt-4">
            <AppButton variant="outline" size="sm" @click="router.push('/skills')">
              {{ $t('dashboard.home.graph.manage') }}
            </AppButton>
          </div>
        </div>
      </div>
    </section>

      <!-- Courses: the ones being taken first, then the rest -->
      <section
        v-if="section === 'courses' && !loading && !loadFailed && !firstSteps && isDashboardWidgetEnabled('continue_learning')"
        class="mb-10"
        data-testid="home-widget-courses"
      >
        <div class="mb-3 flex min-h-11 items-center justify-between gap-3">
          <h2 class="min-w-0 text-base font-semibold text-foreground">
            <RouterLink v-if="compactHome" to="/learn?tab=courses" class="pressable inline-flex min-h-11 items-center gap-1" data-testid="home-open-courses">
              {{ $t('dashboard.home.courses.title') }}
              <svg aria-hidden="true" class="size-4 shrink-0 text-muted-foreground rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 5 7 7-7 7"/></svg>
            </RouterLink>
            <template v-else>{{ $t('dashboard.home.courses.title') }}</template>
          </h2>
          <div class="flex items-center gap-3">
            <span v-if="courseItems.length > 0" class="hidden text-xs text-muted-foreground md:inline">
              {{ $t('dashboard.home.courses.count', { count: courseItems.length }, courseItems.length) }}
            </span>
            <!-- Phone only: one switch lays out both sections -->
            <div
              v-if="courseItems.length > 0 || tutorialItems.length > 0"
              class="home-layout-switch"
              role="radiogroup"
              :aria-label="t('dashboard.home.layout.label')"
              data-testid="home-layout-switch"
            >
              <button
                v-for="choice in LAYOUT_CHOICES"
                :key="choice.value"
                type="button"
                role="radio"
                class="home-layout-switch__option pressable"
                :aria-checked="cardLayout === choice.value"
                :aria-label="t(choice.labelKey)"
                :title="t(choice.labelKey)"
                :data-testid="`home-layout-${choice.value}`"
                @click="cardLayout = choice.value"
              >
                <svg v-if="choice.value === 'row'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                  <rect x="3" y="5" width="8" height="14" rx="2" /><rect x="13" y="5" width="8" height="14" rx="2" />
                </svg>
                <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                  <rect x="4" y="3" width="16" height="8" rx="2" /><rect x="4" y="13" width="16" height="8" rx="2" />
                </svg>
              </button>
            </div>
          </div>
        </div>

        <!-- Empty state (shadow, no border) -->
        <div
          v-if="courses.length === 0"
          class="rounded-xl bg-card p-12 text-center shadow-sm"
        >
          <svg class="mx-auto mb-3 h-10 w-10 text-muted-foreground/30" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
            <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253" />
          </svg>
          <p class="text-sm font-medium text-foreground">{{ $t('dashboard.home.courses.emptyTitle') }}</p>
          <p class="mt-1 text-xs text-muted-foreground">
            {{ $t('dashboard.home.courses.emptyBody') }}
          </p>
          <router-link
            v-if="isInstructor && isInstructorMode"
            to="/instructor/composer/new?kind=course"
            class="inline-flex items-center mt-4 px-4 py-2 text-sm font-medium rounded-lg bg-primary text-primary-foreground hover:bg-primary-hover transition-colors"
          >
            {{ $t('dashboard.home.courses.create') }}
          </router-link>
        </div>

        <!-- Workspace-filtered empty state -->
        <div
          v-else-if="activeWorkspace && courseItems.length === 0"
          data-testid="home-courses-workspace-empty"
          class="rounded-xl border border-dashed border-border bg-card p-10 text-center"
        >
          <p class="text-sm font-medium text-foreground">
            {{ $t('settings.workspaces.filteredEmptyCoursesTitle', { workspace: activeWorkspace.name }) }}
          </p>
          <p class="mt-1 text-xs text-muted-foreground">
            {{ $t('settings.workspaces.filteredEmptyCoursesBody') }}
          </p>
          <div class="mt-4 flex flex-wrap justify-center gap-2">
            <AppButton size="sm" data-testid="home-courses-show-all" @click="showAllLearning">
              {{ $t('settings.workspaces.switchAllLearning') }}
            </AppButton>
            <AppButton variant="outline" size="sm" @click="router.push('/settings/personalization?group=workspaces')">
              {{ $t('settings.workspaces.manageItems') }}
            </AppButton>
          </div>
        </div>

        <MotionList
          v-else-if="courseItems.length > 0"
          :appear="firstFill"
          class="home-cards"
          :class="`home-cards--${cardLayout}`"
          :data-layout="cardLayout"
          data-testid="home-courses-list"
        >
          <HomeLearningCard
            v-for="course in courseItems"
            :key="course.id"
            class="home-cards__item"
            :course="course"
            :timing="timingFor(course.id)"
            :enrollment="enrollmentFor(course.id)"
            :progress-bar="continueLearningShowProgress"
          />
          <!-- trailing gap: WebKit drops a scroll container's end padding -->
          <div key="trailing-gap" class="home-cards__gap" aria-hidden="true" />
        </MotionList>
      </section>

      <!-- Tutorials -->
      <section
        v-if="section === 'tutorials' && !loading && tutorialItems.length > 0 && isDashboardWidgetEnabled('continue_learning')"
        class="mb-10"
        data-testid="home-widget-tutorials"
      >
        <div class="mb-3 flex items-center justify-between gap-3">
          <h2 class="min-w-0 text-base font-semibold text-foreground">
          <RouterLink v-if="compactHome" to="/learn?tab=tutorials" class="pressable inline-flex min-h-11 items-center gap-1" data-testid="home-open-tutorials">
            {{ $t('dashboard.home.tutorials.title') }}
            <svg aria-hidden="true" class="size-4 shrink-0 text-muted-foreground rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 5 7 7-7 7"/></svg>
          </RouterLink>
          <template v-else>{{ $t('dashboard.home.tutorials.title') }}</template>
        </h2>
          <span class="text-xs text-muted-foreground">
            {{ $t('dashboard.home.tutorials.count', { count: tutorialItems.length }, tutorialItems.length) }}
          </span>
        </div>
        <MotionList
          :appear="firstFill"
          class="home-cards"
          :class="`home-cards--${cardLayout}`"
          :data-layout="cardLayout"
          data-testid="home-tutorials-list"
        >
          <HomeLearningCard
            v-for="tut in tutorialItems"
            :key="tut.id"
            class="home-cards__item"
            :course="tut"
            :timing="timingFor(tut.id)"
            :enrollment="enrollmentFor(tut.id)"
            :progress-bar="continueLearningShowProgress"
          />
          <div key="trailing-gap" class="home-cards__gap" aria-hidden="true" />
        </MotionList>
      </section>

      <!-- Instructor Review Inbox widget (role-gated) -->
      <section
        v-if="section === 'review_inbox' && isInstructor && isDashboardWidgetEnabled('review_inbox')"
        class="mb-6 rounded-xl border border-border bg-card p-4 space-y-3"
        data-testid="home-widget-review_inbox"
      >
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-sm font-semibold text-foreground">{{ $t('plugins.widgets.items.review_inbox.title') }}</h2>
            <p class="text-xs text-muted-foreground mt-0.5">{{ $t('plugins.widgets.items.review_inbox.description') }}</p>
          </div>
          <AppButton variant="outline" size="xs" @click="router.push('/instructor/inbox')">
            {{ $t('nav.primary.inbox') }} ({{ filteredInboxItems.length }})
          </AppButton>
        </div>
        <ul v-if="visibleInboxItems.length > 0" class="space-y-1.5">
          <li
            v-for="item in visibleInboxItems"
            :key="item.id"
            data-testid="home-review-inbox-item"
            class="flex items-center justify-between gap-2 rounded-lg border border-border/70 bg-background/60 px-3 py-1.5 text-xs"
          >
            <span class="truncate font-medium text-foreground">{{ item.title }}</span>
            <span v-if="item.subtitle" class="shrink-0 text-muted-foreground">{{ item.subtitle }}</span>
          </li>
        </ul>
      </section>

      <!-- Guardian Family Planner widget (role-gated) -->
      <section
        v-if="section === 'family_planner' && isParent && isDashboardWidgetEnabled('family_planner')"
        :data-compact="String(familyPlannerCompact)"
        class="mb-6 rounded-xl border border-border bg-card p-4 space-y-3"
        data-testid="home-widget-family_planner"
      >
        <div class="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 class="text-sm font-semibold text-foreground">{{ $t('plugins.widgets.items.family_planner.title') }}</h2>
            <p class="text-xs text-muted-foreground mt-0.5">{{ $t('plugins.widgets.items.family_planner.description') }}</p>
          </div>
          <AppButton variant="outline" size="xs" @click="router.push('/guardian?tab=planner')">
            {{ $t('guardian.notebook.planner') }} ({{ guardianChildCount }})
          </AppButton>
        </div>
        <ul v-if="visibleFamilyActivities.length > 0" class="space-y-1.5">
          <li
            v-for="act in visibleFamilyActivities"
            :key="act.id"
            data-testid="home-family-activity-item"
            class="flex items-center justify-between gap-2 rounded-lg border border-border/70 bg-background/60 px-3 text-xs"
            :class="familyPlannerCompact ? 'py-1' : 'py-2'"
          >
            <span class="truncate font-medium text-foreground">{{ act.title }}</span>
            <span v-if="!familyPlannerCompact" class="shrink-0 text-muted-foreground">{{ act.scheduled_day }}</span>
          </li>
        </ul>
      </section>

      <!-- Local Private Automation Reminders widget -->
      <section
        v-if="section === 'automation_reminders' && isDashboardWidgetEnabled('automation_reminders') && visibleAutomationReminders.length > 0"
        class="mb-6 rounded-xl border border-border bg-card p-4 space-y-2.5"
        data-testid="home-widget-automation_reminders"
      >
        <div class="flex items-center justify-between gap-2">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('plugins.widgets.items.automation_reminders.title') }}</h2>
          <AppButton variant="ghost" size="xs" @click="router.push('/settings/plugins?group=automation')">
            {{ $t('settings.nav.heading') }}
          </AppButton>
        </div>
        <ul class="space-y-2">
          <li
            v-for="rem in visibleAutomationReminders"
            :key="rem.id"
            class="flex items-start justify-between gap-3 rounded-lg border border-border/70 bg-background/60 px-3 py-2 text-xs"
            :data-testid="`home-reminder-${rem.id}`"
          >
            <span class="min-w-0 flex-1 text-foreground">
              <strong class="font-medium">{{ rem.title }}</strong>
              <span v-if="rem.note" class="block text-muted-foreground">{{ rem.note }}</span>
            </span>
            <AppButton
              v-if="!rem.completed"
              variant="ghost"
              size="xs"
              @click="dismissReminder(rem.id)"
            >
              {{ $t('plugins.automation.reminders.dismiss') }}
            </AppButton>
          </li>
        </ul>
      </section>
      </template>
    </div>
    </div>

    <!-- Loading skeleton -->
    <div v-if="loading">
      <!-- Enrolled skeleton -->
      <div class="mb-10">
        <div class="mb-4 h-5 w-40 animate-pulse rounded bg-muted" />
        <div class="flex gap-4 overflow-hidden">
          <div v-for="i in 3" :key="i" class="w-64 shrink-0 animate-pulse rounded-xl bg-card shadow-sm">
            <div class="aspect-[16/9] bg-muted rounded-t-xl" />
            <div class="p-4">
              <div class="h-4 w-3/4 rounded bg-muted mb-2" />
              <div class="h-3 w-1/2 rounded bg-muted" />
            </div>
          </div>
        </div>
      </div>

      <!-- Recommended skeleton (shadow only, no border) -->
      <div v-if="!focusLayout" class="mb-4 h-5 w-48 animate-pulse rounded bg-muted" />
      <div v-if="!focusLayout" class="grid gap-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
        <div v-for="i in 8" :key="i" class="animate-pulse overflow-hidden rounded-xl bg-card shadow-sm">
          <div class="aspect-[16/9] bg-muted" />
          <div class="p-4 space-y-2">
            <div class="flex gap-2">
              <div class="h-4 w-16 rounded bg-muted" />
              <div class="h-4 w-12 rounded bg-muted" />
            </div>
            <div class="h-5 w-4/5 rounded bg-muted" />
            <div class="h-4 w-full rounded bg-muted" />
            <div class="mt-2 flex items-center gap-2">
              <div class="h-5 w-5 rounded-full bg-muted" />
              <div class="h-3 w-20 rounded bg-muted" />
            </div>
          </div>
        </div>
      </div>
    </div>

    <HomeCustomization
      :open="showCustomizeHome"
      :section-order="sectionOrder"
      :card-layout="cardLayout"
      @update:card-layout="cardLayout = $event"
      @close="showCustomizeHome = false"
    />
    <AppModal :open="showSamples" :title="t('settings.dashboard.addSamples')" max-width="46rem" mobile-fullscreen @close="showSamples = false">
      <DeveloperSeedsPanel add-only @installed="refreshSamples" />
    </AppModal>

    <!-- Floating diagnostic button (mobile only, for iOS freeze debugging) -->
    <button
      v-if="isMobilePlatform && isDev"
      class="fixed bottom-20 end-3 z-50 flex h-8 w-8 items-center justify-center rounded-full bg-destructive/80 text-white shadow-lg text-xs font-bold"
      @click="readDiagLog"
      :title="$t('dashboard.home.diag.read')"
    >
      D
    </button>

    <!-- Diagnostic overlay -->
    <Teleport to="body">
      <div v-if="showDiag" class="fixed inset-0 z-[100] bg-black/80 p-4 overflow-y-auto" @click.self="showDiag = false">
        <div class="bg-card rounded-xl p-4 max-w-lg mx-auto mt-12">
          <div class="flex items-center justify-between mb-2">
            <h3 class="text-sm font-semibold text-foreground">diag.log</h3>
            <button class="text-xs text-muted-foreground" @click="showDiag = false">{{ $t('common.actions.close') }}</button>
          </div>
          <pre class="text-[0.55rem] text-muted-foreground whitespace-pre-wrap leading-tight max-h-[70vh] overflow-y-auto">{{ diagLog ?? $t('common.actions.loading') }}</pre>
        </div>
      </div>
    </Teleport>

    <!-- Goal detail modal -->
    <AppModal
      :open="!!selectedGoal"
      :title="selectedGoal?.label ?? ''"
      max-width="40rem"
      @close="selectedGoalId = null"
    >
      <div v-if="selectedGoal">
        <LearningPathView v-if="goalPaths[selectedGoal.id]" :path="goalPaths[selectedGoal.id]!" />
        <p v-else class="py-8 text-center text-sm text-muted-foreground">
          {{ $t('common.actions.loading') }}
        </p>
        <div class="mt-5 flex flex-wrap items-center justify-end gap-2">
          <GoalBadgePicker :goal-id="selectedGoal.id" />
          <AppButton variant="outline" size="sm" @click="selectedGoalId = null">
            {{ $t('common.actions.close') }}
          </AppButton>
          <AppButton size="sm" @click="router.push('/goals')">
            {{ $t('dashboard.home.goals.viewAll') }}
          </AppButton>
        </div>
      </div>
    </AppModal>
  </div>
</template>

<style scoped>
.home-greeting {
  font-family: var(--font-display);
  font-size: 1.5rem;
  font-weight: 400;
  line-height: var(--display-leading, 1.3);
  color: var(--app-foreground);
  letter-spacing: var(--display-tracking, -0.01em);
}

@media (min-width: 640px) {
  .home-greeting {
    font-size: 1.75rem;
  }
}

.home-focus {
  display: flex;
  flex: none;
  align-items: center;
  gap: 0.625rem;
  min-height: 2.75rem;
  padding-inline: 0.875rem;
  border: 1px solid var(--app-border);
  border-radius: 0.75rem;
  background: var(--app-card);
  color: var(--app-foreground);
  font-size: 0.8125rem;
  font-weight: 600;
}
@media (hover: hover) {
  .home-focus:hover { background: var(--app-muted); }
}
.home-focus:focus-visible { outline: 2px solid var(--app-ring, var(--app-primary)); outline-offset: 2px; }
.home-focus[aria-checked="true"] {
  border-color: var(--app-primary);
  background: color-mix(in srgb, var(--app-primary) 12%, var(--app-card));
  color: var(--app-primary-text);
}
.home-focus__track {
  flex: none;
  width: 2.25rem;
  padding: 0.125rem;
  border-radius: 9999px;
  background: var(--app-muted-foreground);
  transition: background var(--duration-fast);
}
.home-focus__thumb {
  display: block;
  width: 1rem;
  height: 1rem;
  border-radius: 9999px;
  background: var(--app-card);
  transition: margin var(--duration-fast);
}
.home-focus[aria-checked="true"] .home-focus__track { background: var(--app-primary); }
.home-focus[aria-checked="true"] .home-focus__thumb { margin-inline-start: 1rem; background: var(--app-primary-foreground); }
/* Without room beside the greeting the switch takes a row of its own under it. */
@media (max-width: 1023px) {
  .home-header { flex-wrap: wrap; }
  .home-focus { flex-basis: 100%; }
}
/* Focused: one column, with the course to resume as large as it gets while its
   Resume button stays above the fold (the cover is 16:9 of this width). */
.home-sections--focus { max-width: clamp(28rem, (100dvh - 31rem) * 16 / 9, 44rem); margin-inline: auto; }
.home-sections--focus :deep(.resume-card) { grid-template-columns: minmax(0, 1fr); }
.home-sections--focus :deep(.resume-body h3) { font-size: 1.375rem; }
.home-sections--focus :deep(.resume-body p) { font-size: 0.875rem; }
.home-goal-next {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  margin-block-end: 0.75rem;
  font-size: 0.8125rem;
  color: var(--app-muted-foreground);
  overflow-wrap: anywhere;
}
.home-goal-path {
  flex: none;
  min-height: 2.75rem;
  font-weight: 600;
  color: var(--app-primary-ink);
}
@media (hover: hover) {
  .home-goal-path:hover { text-decoration: underline; text-underline-offset: 0.2em; }
}

/* Use the dashboard's available width, including any open sidebar. */
.home-dashboard { container-type: inline-size; }
.home-sections {
  display: grid;
  column-gap: clamp(0.5rem, 2cqi, 1rem);
  grid-template-columns: minmax(0, 1fr);
  align-items: start;
}
.home-sections > * { min-width: 0; grid-column: 1 / -1; }
@media (min-width: 768px) and (min-height: 32rem) {
  @container (min-width: 43rem) {
    .home-sections--paired { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .home-sections--paired > .home-highlight { grid-column: auto; align-self: stretch; }
  }
}
.home-panel {
  container-type: inline-size;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 1rem;
  padding: clamp(0.875rem, 2cqi, 1.125rem);
  background: var(--app-card);
  overflow-wrap: anywhere;
}
.home-panel-heading {
  font-size: 1rem;
  font-weight: 650;
}
.home-hero {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 0.75rem;
}
.home-hero-cta { align-self: flex-start; white-space: normal; text-align: start; }
/* On the solid highlight panel the call to action is inverted: foreground fill, highlight label. */
.highlight-fill .home-hero-cta {
  background: var(--app-card-foreground);
  color: var(--app-card);
}
@media (hover: hover) {
  .highlight-fill .home-hero-cta:hover:not(:disabled) {
    background: var(--app-card-foreground);
    box-shadow: none;
    text-decoration: underline;
    text-underline-offset: 0.2em;
  }
}
.metrics-details-button {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  min-height: 2.75rem;
  font-size: 0.8125rem;
  color: var(--app-primary-ink);
}
.metrics-headlines {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.4rem;
  text-align: center;
}
.metrics-headlines > div { display: grid; grid-template-rows: 1fr auto; gap: 0.25rem; }
.metrics-headlines dt { grid-row: 2; font-size: 0.75rem; color: var(--app-muted-foreground); }
.metrics-headlines dd {
  grid-row: 1;
  display: grid;
  place-items: center;
  min-height: 3.75rem;
  font-size: clamp(0.875rem, 5cqi, 1.25rem);
  font-variant-numeric: tabular-nums;
}
.metrics-headlines > div + div { border-inline-start: 1px solid var(--app-border); padding-inline-start: 0.4rem; }
.metrics-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  margin-block-start: auto;
  border-block-start: 1px solid var(--app-border);
  padding-block-start: 0.55rem;
  font-size: 0.75rem;
  color: var(--app-muted-foreground);
}
.metrics-bars { display: flex; flex: none; align-items: end; gap: 3px; height: 1.25rem; }
.metrics-bars span { width: 5px; border-radius: 2px; background: var(--app-primary-ink); }
.metrics-bars .metrics-bar-missing { background: var(--app-border); }
.confidence-ring {
  position: relative;
  flex: none;
  width: min(100%, 3.75rem);
  aspect-ratio: 1;
  display: grid;
  place-items: center;
  font-size: 0.95rem;
  font-variant-numeric: tabular-nums;
}
.confidence-ring svg {
  position: absolute;
  inset: 0;
  width: 100%;
  fill: none;
  stroke-width: 6;
  transform: rotate(-90deg);
}
.confidence-track { stroke: var(--app-border); }
.confidence-fill {
  stroke: var(--app-primary-ink);
  stroke-linecap: round;
}
.home-evidence-link {
  display: inline-block;
  color: var(--app-primary-ink);
  font-size: 0.8125rem;
  font-weight: 600;
  text-decoration: underline;
  text-underline-offset: 0.15em;
}
.home-trend {
  border-block-start: 1px solid var(--app-border);
  padding-block-start: 0.75rem;
}

/* Course and tutorial cards: a grid on desktop; on a phone a sideways row
   (default) or full-width stack, as the layout switch says. */
.home-cards {
  display: grid;
  gap: 1rem;
  grid-template-columns: repeat(auto-fill, minmax(13rem, 1fr));
}
.home-cards__gap { display: none; }
@media (max-width: 767px) {
  .home-cards--row {
    display: flex;
    gap: 0.75rem;
    overflow-x: auto;
    margin-inline: -1rem;
    padding-inline: 1rem;
    padding-bottom: 0.25rem;
    scroll-snap-type: x mandatory;
    scroll-padding-inline: 1rem;
    scrollbar-width: none;
  }
  .home-cards--row > .home-cards__item {
    flex: 0 0 min(15rem, 78%);
    height: auto;
    scroll-snap-align: start;
  }
  .home-cards--row > .home-cards__item :deep(.home-card__title) {
    min-block-size: 2lh;
  }
  .home-cards--row > .home-cards__gap {
    display: block;
    flex: 0 0 0.25rem;
  }
  .home-cards--stacked {
    grid-template-columns: 1fr;
    gap: 0.75rem;
  }
}

/* Phones only: desktop keeps its grid. */
.home-layout-switch {
  display: none;
  overflow: hidden;
  border: 1px solid var(--app-border);
  border-radius: 0.625rem;
  background: var(--app-card);
}
@media (max-width: 767px) {
  .home-layout-switch { display: inline-flex; }
}
.home-layout-switch__option {
  display: grid;
  place-items: center;
  width: 2.75rem;
  height: 2.75rem;
  color: var(--app-muted-foreground);
}
.home-layout-switch__option + .home-layout-switch__option {
  border-inline-start: 1px solid var(--app-border);
}
.home-layout-switch__option svg { width: 1.125rem; height: 1.125rem; }
.home-layout-switch__option[aria-checked="true"] {
  background: color-mix(in srgb, var(--app-primary) 18%, transparent);
  color: var(--app-primary-ink);
}
.home-layout-switch__option:focus-visible {
  outline: 2px solid var(--app-ring, var(--app-primary));
  outline-offset: -2px;
}

/* Supporting impact and skill totals. */
.stat-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(100%, 8rem), 1fr));
  gap: 0.5rem;
  border-block-start: 1px solid var(--app-border);
  padding-block-start: 0.75rem;
}
.stat-card {
  display: flex;
  align-items: flex-start;
  border-radius: 0.625rem;
  background: var(--app-background);
}
.stat-action {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: flex-start;
  gap: 0.25rem;
  min-width: 0;
  min-height: 2.75rem;
  padding: 0.5rem;
  border-radius: inherit;
  text-align: start;
}
@media (hover: hover) {
  .stat-action:hover { background: var(--app-muted); }
}
.stat-head { display: flex; align-items: center; gap: 0.375rem; }
.stat-tip :deep(.infotip-trigger) { width: 1.5rem; height: 1.75rem; }
.stat-icon { flex: none; color: var(--app-primary-ink); }
.stat-icon svg { width: 0.9rem; height: 0.9rem; }
.stat-label { font-size: 0.75rem; color: var(--app-muted-foreground); }
.stat-value {
  font-size: 1.125rem;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  line-height: 1.15;
}

/* Goals rail */
.goal-card {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  width: min(19rem, 85vw);
  flex-shrink: 0;
  cursor: pointer;
  padding: 0.65rem;
  border-radius: 0.85rem;
  background: var(--app-card);
  box-shadow: 0 1px 2px rgb(0 0 0 / 5%);
  --press-scale: 0.98;
}
@media (hover: hover) {
  .goal-card:hover {
    box-shadow: 0 4px 12px rgb(0 0 0 / 8%);
    transform: translateY(-1px);
  }
}
.goal-card--add {
  justify-content: center;
  border: 1px dashed var(--app-border);
  background: transparent;
  box-shadow: none;
}

/* Skill graph chips */
.graph-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  max-width: 100%;
  font-size: 0.75rem;
  padding: 0.2rem 0.6rem;
  border-radius: 999px;
  background: var(--app-muted);
  color: var(--app-foreground);
}
/* A long name gives way; the level beside it is always read in full. */
.graph-chip__name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.graph-chip .bloom-steps { flex-shrink: 0; }
@media (hover: hover) {
  .graph-chip:hover {
    background: color-mix(in srgb, var(--app-primary) 16%, var(--app-muted));
  }
}
.graph-chip--teaching {
  background: color-mix(in srgb, var(--app-primary) 85%, black);
  color: white;
}
.graph-chip--teaching .bloom-steps {
  --bloom-on: currentColor;
  --bloom-hollow: color-mix(in srgb, currentColor 55%, transparent);
  --bloom-muted: color-mix(in srgb, currentColor 80%, transparent);
}
.graph-chip--private {
  opacity: 0.55;
  border: 1px dashed var(--app-border);
}

.home-header--phone {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  gap: 0.375rem;
  margin-bottom: 0.625rem;
}
.home-header--phone .home-greeting { overflow-wrap: anywhere; }
.home-header--phone .home-greeting:not(:lang(en)) { font-size: 1.3125rem; }
.home-header--phone .home-focus {
  grid-column: 2;
  max-width: min(9rem, 42vw);
  overflow-wrap: anywhere;
  padding-inline: 0.375rem;
  border-color: transparent;
  background: transparent;
}
.home-header--phone .home-focus:lang(fr) { width: max-content; max-width: 55vw; gap: 0.375rem; padding-inline: 0; }
.home-header--phone .home-focus > svg { display: none; }
.home-goal-trigger {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 0.375rem;
  min-height: 44px;
  font-size: 0.875rem;
  font-weight: 600;
}
.home-goal-trigger svg { color: var(--app-primary-text); }
</style>
