<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { onBeforeRouteLeave, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'

const { t } = useI18n()
import { useAuth } from '@/composables/useAuth'
import { useP2P } from '@/composables/useP2P'
import { useContentSync } from '@/composables/useContentSync'
import { usePlatform } from '@/composables/usePlatform'
import { useSettings } from '@/composables/useSettings'
import GoalBadge from '@/components/goals/GoalBadge.vue'
import GoalBadgePicker from '@/components/goals/GoalBadgePicker.vue'
import { resolveGoalBadge } from '@/utils/goalBadge'
import { useGoals } from '@/composables/useGoals'
import { useMode } from '@/composables/useMode'
import HomeQuickActions from '@/components/HomeQuickActions.vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useDashboardWidgetPreferences } from '@/composables/useWidgetConfig'
import { useAutomationRules } from '@/composables/useAutomationRules'
import { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } from '@/composables/useWorkspaces'
import WelcomeBooks from '@/components/guardian/WelcomeBooks.vue'
import HomeCustomization from '@/components/settings/HomeCustomization.vue'
import { useHomeSectionOrder } from '@/composables/useHomeSectionOrder'
import DeveloperSeedsPanel from '@/components/settings/DeveloperSeedsPanel.vue'
import type { SeedCatalog } from '@/types'
import { AppButton, InfoTip, AppModal, MotionList } from '@/components/ui'
import WorkspaceSwitcherBar from '@/components/workspaces/WorkspaceSwitcherBar.vue'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { useSkillBloom } from '@/composables/useSkillBloom'
import { sanitizeSvg } from '@/utils/sanitize'
import HomeLearningCard from '@/components/course/HomeLearningCard.vue'
import CoverOverlays from '@/components/course/CoverOverlays.vue'
import { useCourseTimings } from '@/composables/useCourseTimings'
import { useHomeCardLayout, type HomeCardLayout } from '@/composables/useDisplayChoices'
import { formatLength, formatLessonLength, lengthKind, startedProgress } from '@/utils/courseLength'
import LearningPathView from '@/components/skills/LearningPathView.vue'
import HomeInterviewCard from '@/components/interviews/HomeInterviewCard.vue'
import type {
  Course,
  DerivedSkillState,
  Enrollment,
  FamilyActivity,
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
const { isInstructorMode } = useMode()
const { isInstructor, isParent } = useAccountStatus()
const {
  widgetOrder: dashboardWidgetOrder,
  isWidgetEnabled: isDashboardWidgetEnabled,
  getWidgetOption: getDashboardWidgetOption,
} = useDashboardWidgetPreferences()
const { reminders: automationReminders, dismissReminder } = useAutomationRules()
const guardianChildCount = ref(0)
const instructorInboxItems = ref<InboxItem[]>([])
const familyPlannerActivities = ref<FamilyActivity[]>([])

const sectionOrder = useHomeSectionOrder(dashboardWidgetOrder)
const { order: homeSections } = sectionOrder
const showHero = computed(() => !loadFailed.value && !firstSteps.value && !loading.value &&
  isDashboardWidgetEnabled('continue_learning'))
const pairHighlights = computed(() =>
  showHero.value && isDashboardWidgetEnabled('skill_progress') &&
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
  if (updated) courses.value = updated
}

const loading = ref(true)
const enrollments = ref<Enrollment[]>([])
const courses = ref<Course[]>([])
const enrolledCourseMap = ref<Record<string, Course>>({})

// ── Reputation + skill graph + goals (Option C cockpit) ──────────
const reputation = ref<FullReputationAssertion[]>([])
const usernameConflict = ref<{ username: string; winner_did: string } | null>(null)
const myGraph = ref<PublicSkillGraph | null>(null)
/** Same per-skill states the Credentials page averages, so the two agree. */
const derivedStates = ref<DerivedSkillState[]>([])
const goalPaths = ref<Record<string, LearningPath>>({})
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
// Credential confidence, not the reputation assertions' sample-size
// confidence: the card sits beside "Skills proven" and explains itself in
// terms of credentials.
const avgConfidence = computed(() => {
  const list = derivedStates.value
  if (list.length === 0) return 0
  return Math.round((list.reduce((s, d) => s + d.confidence, 0) / list.length) * 100)
})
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
  const [rep, graph, did] = await Promise.all([
    invoke<FullReputationAssertion[]>('get_reputation', { query: {} }).catch(() => []),
    invoke<PublicSkillGraph>('get_my_skill_graph').catch(() => null),
    invoke<string | null>('get_local_did').catch(() => null),
  ])
  reputation.value = rep
  myGraph.value = graph
  derivedStates.value = did
    ? await invoke<DerivedSkillState[]>('list_derived_states', { subjectDid: did }).catch(() => [])
    : []
  // The conflict check goes over the network; goal paths are local and
  // should not wait behind it.
  const paths = loadGoalPaths()
  usernameConflict.value = await invoke<{ username: string; winner_did: string } | null>(
    'check_my_username_conflict',
  ).catch(() => null)
  await paths
}

async function loadGoalPaths() {
  const entries = await Promise.all(
    goals.value.map(async (t) => [t.id, await pathFor(t).catch(() => null)] as const),
  )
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
      .then((items) => { instructorInboxItems.value = items })
      .catch(() => { instructorInboxItems.value = [] })
  }
  if (isParent?.value) {
    void invoke<{ role: string }[]>('guardian_list_links')
      .then((links) => {
        guardianChildCount.value = links.filter((l) => l.role === 'guardian').length
      })
      .catch(() => { guardianChildCount.value = 0 })
    const today = new Date().toISOString().slice(0, 10)
    void invoke<PlannerWeek>('family_planner_week', { start: today })
      .then((week) => {
        familyPlannerActivities.value = [...(week?.activities ?? []), ...(week?.carry_over ?? [])]
      })
      .catch(() => { familyPlannerActivities.value = [] })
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
const filteredEnrollments = computed(() =>
  enrollments.value.filter((e) => includesCourse(e.course_id)),
)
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
})

async function showAllLearning() {
  workspaceActionError.value = null
  try {
    await switchWorkspace(ALL_LEARNING_WORKSPACE_ID)
  } catch {
    workspaceActionError.value = t('settings.workspaces.actionError')
  }
}

// Single highest-value next action, surfaced as the dashboard hero. Priority:
// resume an in-progress course → set a first target → start a first course →
// browse. Keeps the landing screen action-oriented rather than passive.
interface HeroAction {
  eyebrow: string
  title: string
  cta: string
  to: string
  /** The course to resume: the banner shows its cover and progress. */
  course?: Course
}
const heroAction = computed<HeroAction>(() => {
  const enrolled = filteredEnrollments.value[0]
  if (enrolled) {
    return {
      eyebrow: t('dashboard.home.hero.resumeEyebrow'),
      title: enrolledCourseMap.value[enrolled.course_id]?.title ?? t('dashboard.home.hero.resumeTitleFallback'),
      cta: t('dashboard.home.hero.resumeCta'),
      to: `/learn/${enrolled.course_id}`,
      course: enrolledCourseMap.value[enrolled.course_id],
    }
  }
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

// The resume banner's line: "42% · 5h 40m left · next: Routing basics (14 min)".
const heroTiming = computed(() => (heroAction.value.course ? timingFor(heroAction.value.course.id) : null))
const heroMeta = computed(() => {
  const course = heroAction.value.course
  const timing = heroTiming.value
  if (!course || !timing) return null
  const kind = lengthKind(course.kind)
  const progress = startedProgress(timing)
  const next = timing.progress
  return {
    percent: progress ? t('courses.progress.percent', { percent: progress.percent ?? 0 }) : null,
    left: progress && progress.remaining_seconds > 0
      ? t('courses.progress.left', { time: formatLength(progress.remaining_seconds, kind, t) })
      : null,
    next: next?.next_element_title && next.next_element_seconds
      ? t('dashboard.home.hero.next', { title: next.next_element_title, length: formatLessonLength(next.next_element_seconds, t) })
      : null,
  }
})

onMounted(loadHome)
async function loadHome() {
  loading.value = true
  loadFailed.value = false
  try {
    const syncStartedAt = performance.now()
    startContentSync()

    const coursesBeforeSync = await invoke<Course[]>('list_courses').catch(() => [])
    const beforeCount = coursesBeforeSync.length

    const hydrated = await invoke<number>('hydrate_catalog_courses', { limit: 200 }).catch((e) => {
      console.warn('Catalog hydration skipped on Home:', e)
      return 0
    })

    const [allCourses, allEnrollments] = await Promise.all([
      invoke<Course[]>('list_courses'),
      invoke<Enrollment[]>('list_enrollments'),
    ])
    courses.value = allCourses
    enrollments.value = allEnrollments
    void refreshTimings()

    if (!allCourses.length && !allEnrollments.length) {
      void invoke<SeedCatalog>('dev_seed_catalog').then(catalog => {
        samplesAvailable.value = catalog.enabled && catalog.resources.some(r => r.category === 'Courses' && !r.installed)
      }).catch(() => { samplesAvailable.value = false })
    }

    // Build map of enrolled course IDs to course objects
    for (const enrollment of allEnrollments) {
      const course = allCourses.find(c => c.id === enrollment.course_id)
      if (course) {
        enrolledCourseMap.value[enrollment.course_id] = course
      }
    }

    completeContentSync({
      hydrated,
      beforeCourses: beforeCount,
      afterCourses: allCourses.length,
      durationMs: Math.round(performance.now() - syncStartedAt),
    })
  } catch (e) {
    loadFailed.value = true
    failContentSync(String(e))
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div>
    <!-- Greeting -->
    <div class="mb-6 flex items-start justify-between gap-3">
      <div class="min-w-0">
        <h1 class="home-greeting">
          {{ greeting }}{{ firstName ? `, ${firstName}` : '' }}
        </h1>
        <p class="mt-1 text-sm text-muted-foreground">
          {{ p2pStatus?.is_running ? t('network.appOnline') : p2pStatus != null ? t('network.appOffline') : t('network.appStarting') }}
        </p>
      </div>
      <div class="flex shrink-0 items-center gap-2">
        <HomeQuickActions :teaching="isInstructorMode" />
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
    </div>

    <!-- Private Workspace Switcher (Area 06) -->
    <WorkspaceSwitcherBar
      test-id-prefix="home"
      :shown="workspaceShownCount"
      :total="workspaceTotalCount"
    />
    <p v-if="workspaceActionError" role="alert" class="mb-4 text-xs text-destructive">
      {{ workspaceActionError }}
    </p>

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

    <div v-if="loadFailed" role="alert" class="mb-4">
      {{ t('settings.workspaces.loadItemsError') }}
      <AppButton @click="loadHome">{{ t('common.actions.retry') }}</AppButton>
    </div>
    <section v-if="firstSteps" class="mx-auto mb-8 max-w-2xl py-4 text-center">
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
    <div class="home-sections" :class="{ 'home-sections--paired': pairHighlights }">
      <template v-for="section in homeSections" :key="section">
      <!-- An interview to join or an invitation to answer -->
      <div
        v-if="section === 'interviews' && isDashboardWidgetEnabled('upcoming_deadlines')"
        data-testid="home-widget-interviews"
      >
        <HomeInterviewCard />
      </div>

      <!-- ═══ Hero: single highest-value next action ═══ -->
      <div
        v-if="section === 'hero' && showHero"
        class="home-highlight mb-6"
        data-testid="home-widget-hero"
      >
        <button
          class="home-hero pressable group"
          :data-testid="heroAction.course ? 'home-resume' : undefined"
          @click="router.push(heroAction.to)"
        >
          <div v-if="heroAction.course" class="home-hero-cover">
            <div v-if="heroAction.course.thumbnail_svg" class="home-hero-art" v-html="sanitizeSvg(heroAction.course.thumbnail_svg)" />
            <div v-else class="home-hero-art home-hero-art--placeholder" />
            <CoverOverlays
              :kind="lengthKind(heroAction.course.kind)"
              :timing="heroTiming"
              :kind-pill="false"
              :length-pill="false"
              :progress-bar="continueLearningShowProgress"
              small
            />
          </div>
          <div class="home-hero-text min-w-0 text-start">
            <p class="home-hero-eyebrow">{{ heroAction.eyebrow }}</p>
            <p class="home-hero-title descender-room">{{ heroAction.title }}</p>
            <p v-if="heroMeta && (heroMeta.percent || heroMeta.next)" class="home-hero-meta" data-testid="home-resume-meta">
              <strong v-if="heroMeta.percent">{{ heroMeta.percent }}</strong>
              <template v-if="heroMeta.left"><span aria-hidden="true"> · </span>{{ heroMeta.left }}</template>
              <template v-if="heroMeta.next"><span v-if="heroMeta.percent" aria-hidden="true"> · </span>{{ heroMeta.next }}</template>
            </p>
          </div>
          <span class="home-hero-cta">
            {{ heroAction.cta }}
            <svg class="h-4 w-4 transition-transform group-hover:translate-x-0.5 rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M5 12h14m0 0l-6-6m6 6l-6 6" />
            </svg>
          </span>
        </button>
      </div>

      <!-- ═══ Reputation stat band + Skill graph summary (skill_progress) ═══ -->
      <div
        v-if="section === 'metrics' && isDashboardWidgetEnabled('skill_progress')"
        class="home-highlight mb-6"
        :data-display-style="skillProgressDisplayStyle"
        data-testid="home-widget-skill_progress"
      >
      <section class="stat-band" :aria-label="t('dashboard.home.sections.metrics')">
        <div class="stat-grid" :class="{ 'stat-grid--instructor': isInstructor }">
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
          <div class="stat-card">
            <button type="button" class="stat-action pressable" @click="router.push('/skills')">
              <span class="stat-head">
                <span aria-hidden="true" class="stat-icon stat-icon--skills">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path stroke-linecap="round" stroke-linejoin="round" d="M9 12.5l2 2 4-4.5M12 3l2.09 1.26 2.43-.1.99 2.22 1.99 1.4-.55 2.37.55 2.37-1.99 1.4-.99 2.22-2.43-.1L12 21l-2.09-1.26-2.43.1-.99-2.22-1.99-1.4.55-2.37L4.5 10l1.99-1.4.99-2.22 2.43.1L12 3z"/></svg>
                </span>
                <span class="stat-label">{{ $t('dashboard.home.stats.skills') }}</span>
              </span>
              <span class="stat-value">{{ skillsProven }}</span>
            </button>
            <InfoTip
              class="stat-tip"
              :label="$t('dashboard.home.stats.skillsTipLabel')"
              :text="$t('dashboard.home.stats.skillsTipText')"
            />
          </div>
          <div class="stat-card">
            <button type="button" class="stat-action pressable" @click="router.push('/reputation')">
              <span class="stat-head">
                <span aria-hidden="true" class="stat-icon stat-icon--confidence">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path stroke-linecap="round" stroke-linejoin="round" d="M12 3l7 3v5c0 4.5-3 8.5-7 10-4-1.5-7-5.5-7-10V6l7-3z"/><path stroke-linecap="round" stroke-linejoin="round" d="M9.5 12l1.8 1.8 3.2-3.6"/></svg>
                </span>
                <span class="stat-label">{{ $t('dashboard.home.stats.confidence') }}</span>
              </span>
              <span class="stat-value">{{ avgConfidence }}%</span>
            </button>
            <InfoTip
              class="stat-tip"
              :label="$t('dashboard.home.stats.confidenceTipLabel')"
              :text="$t('dashboard.home.stats.confidenceTipText')"
            />
          </div>
        </div>
      </section>
      </div>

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
        appear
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
              <BloomSteps class="mt-2" size="sm" :earned="bloom.earned(t.goal_skill_ids[0])" :aim="bloom.aim(t.goal_skill_ids[0])" />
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
          <h2 class="text-base font-semibold text-foreground">{{ $t('dashboard.home.courses.title') }}</h2>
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
          appear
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
          <h2 class="text-base font-semibold text-foreground">{{ $t('dashboard.home.tutorials.title') }}</h2>
          <span class="text-xs text-muted-foreground">
            {{ $t('dashboard.home.tutorials.count', { count: tutorialItems.length }, tutorialItems.length) }}
          </span>
        </div>
        <MotionList
          appear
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
      <div class="mb-4 h-5 w-48 animate-pulse rounded bg-muted" />
      <div class="grid gap-6 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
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
  font-family: 'Libre Baskerville', 'DM Serif Display', Georgia, serif;
  font-size: 1.5rem;
  font-weight: 400;
  line-height: 1.3;
  color: var(--app-foreground);
  letter-spacing: -0.01em;
}

@media (min-width: 640px) {
  .home-greeting {
    font-size: 1.75rem;
  }
}

/* Hero: highest-value next action */
.home-dashboard { container-type: inline-size; }
.home-sections {
  display: grid;
  column-gap: clamp(0.5rem, 2cqi, 1rem);
  grid-template-columns: minmax(0, 1fr);
  align-items: start;
}
.home-sections > * { min-width: 0; grid-column: 1 / -1; }
.home-highlight { container-type: inline-size; }
@container (min-width: 19rem) {
  .home-sections--paired { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .home-sections--paired > .home-highlight { grid-column: auto; align-self: stretch; }
  .home-sections--paired .home-hero,
  .home-sections--paired .stat-band,
  .home-sections--paired .stat-grid { height: 100%; }
}
.home-hero {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 1rem;
  width: 100%;
  padding: 1.1rem 1.25rem;
  border-radius: 1rem;
  text-align: left;
  color: white;
  background:
    radial-gradient(120% 140% at 0% 0%, color-mix(in srgb, var(--app-accent) 65%, transparent), transparent 60%),
    linear-gradient(120deg, color-mix(in srgb, var(--app-primary) 92%, black), color-mix(in srgb, var(--app-primary) 70%, black));
  box-shadow: 0 8px 24px -10px color-mix(in srgb, var(--app-primary) 60%, transparent);
  --press-scale: 0.99;
}
.home-hero:hover {
  transform: translateY(-1px);
  box-shadow: 0 12px 30px -10px color-mix(in srgb, var(--app-primary) 70%, transparent);
}
:global(.dark .home-hero) {
  background:
    radial-gradient(120% 140% at 0% 0%, color-mix(in srgb, var(--app-accent) 20%, transparent), transparent 60%),
    linear-gradient(120deg, color-mix(in srgb, var(--app-primary) 55%, black), color-mix(in srgb, var(--app-primary) 45%, black));
}
.home-hero-eyebrow {
  font-size: 0.7rem;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: inherit;
}
.home-hero-title {
  /* With .descender-room's -0.2em, keeps the 0.15rem gap under the eyebrow. */
  margin-top: calc(0.15rem - 0.2em);
  font-size: 1.1rem;
  font-weight: 600;
  line-height: 1.25;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.home-hero-cta {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  flex-shrink: 0;
  padding: 0.5rem 0.9rem;
  border-radius: 0.625rem;
  font-size: 0.85rem;
  font-weight: 600;
  background: rgb(255 255 255 / 0.16);
}

/* Resume banner with the course cover */
.home-hero-cover {
  position: relative;
  flex: none;
  width: 7.5rem;
  aspect-ratio: 16 / 9;
  overflow: hidden;
  border-radius: 0.625rem;
  box-shadow: 0 2px 8px rgb(0 0 0 / 0.25);
}
.home-hero-art { width: 100%; height: 100%; }
.home-hero-art :deep(svg) { display: block; width: 100%; height: 100%; }
.home-hero-art--placeholder { background: rgb(255 255 255 / 0.14); }
.home-hero-text { flex: 1 1 auto; }
.home-hero-meta {
  margin-top: 0.3rem;
  font-size: 0.75rem;
  line-height: 1.4;
  opacity: 0.9;
  font-variant-numeric: tabular-nums;
}
.home-hero-meta strong { font-weight: 700; }
@container (max-width: 26rem) {
  .home-hero {
    flex-direction: column;
    align-items: stretch;
    gap: 0.5rem;
    padding: clamp(0.625rem, 4cqi, 1rem);
  }
  .home-hero-cover {
    width: min(100%, 7.5rem);
  }
  .home-hero-title {
    white-space: normal;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .home-hero-cta {
    justify-content: space-between;
    min-height: 2.75rem;
    gap: 0.25rem;
    padding: 0.375rem 0.5rem;
  }
}
.home-hero :is(.home-hero-eyebrow, .home-hero-title, .home-hero-meta, .home-hero-cta) {
  overflow-wrap: anywhere;
}
.home-hero-cta svg { flex: none; }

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

/* Reputation stat band */
.stat-band {
  container-type: inline-size;
}
.stat-grid {
  display: grid;
  gap: 0.5rem;
}
.stat-card {
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  border: 1px solid var(--app-border);
  border-radius: 0.75rem;
  background: var(--app-card);
}
.stat-card:hover {
  border-color: var(--app-primary);
}
.stat-action {
  display: flex;
  align-items: center;
  justify-content: space-between;
  align-self: stretch;
  gap: 0.625rem;
  min-width: 0;
  min-height: 2.75rem;
  padding-block: 0.5rem;
  padding-inline: 0.75rem 0.25rem;
  border-radius: inherit;
  text-align: start;
  cursor: pointer;
  --press-scale: 0.98;
}
.stat-head {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-width: 0;
}
.stat-tip {
  margin-inline-end: 0.25rem;
}
.stat-tip :deep(.infotip-trigger) {
  width: 2rem;
  height: 2rem;
}
@container (max-width: 15rem) {
  .stat-grid { gap: 0.25rem; }
  .stat-card { position: relative; grid-template-columns: minmax(0, 1fr); }
  .stat-action {
    flex-direction: column;
    align-items: flex-start;
    justify-content: center;
    gap: 0.125rem;
    padding: 0.375rem 1.875rem 0.375rem 0.5rem;
  }
  .stat-icon { display: none; }
  .stat-tip { position: absolute; inset-inline-end: 0; margin: 0; }
  .stat-tip :deep(.infotip-trigger) { width: 1.875rem; min-height: 2.75rem; }
  .stat-label { font-size: 0.75rem; }
  .stat-value { font-size: 1.1rem; }
}
@container (min-width: 22rem) {
  .stat-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
@container (min-width: 36rem) {
  .stat-grid {
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 0.75rem;
  }
  .stat-grid--instructor {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  .stat-action {
    flex-direction: column;
    align-items: flex-start;
    gap: 0.375rem;
    padding-block: 0.625rem;
  }
  .stat-tip {
    align-self: start;
    margin-block-start: 0.375rem;
  }
}
.stat-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 1.5rem;
  height: 1.5rem;
  flex-shrink: 0;
  border-radius: 0.5rem;
}
.stat-icon svg {
  width: 0.9rem;
  height: 0.9rem;
}
.stat-icon--teaching {
  background: color-mix(in srgb, var(--app-primary) 15%, transparent);
  color: var(--app-primary-ink);
}
.stat-icon--learning {
  background: color-mix(in srgb, var(--app-accent) 15%, transparent);
  color: var(--app-primary-ink);
}
.stat-icon--skills {
  background: color-mix(in srgb, var(--app-success) 15%, transparent);
  color: var(--app-success);
}
.stat-icon--confidence {
  background: color-mix(in srgb, var(--app-governance) 15%, transparent);
  color: var(--app-governance);
}
.stat-label {
  font-size: 0.8125rem;
  overflow-wrap: anywhere;
  color: var(--app-muted-foreground);
}
.stat-value {
  flex-shrink: 0;
  font-size: 1.25rem;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--app-foreground);
  line-height: 1.1;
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
.goal-card:hover {
  box-shadow: 0 4px 12px rgb(0 0 0 / 8%);
  transform: translateY(-1px);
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
.graph-chip:hover {
  background: color-mix(in srgb, var(--app-primary) 16%, var(--app-muted));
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

</style>
