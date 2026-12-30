<script setup lang="ts">
// Instructor-mode home: per-course aggregates + inbox shortcut + instructor-scoped
// dashboard preferences. Aggregates cover what this node knows (local-first) —
// see commands/instructor.rs for the scope caveat.
import { formatDateTime } from '@/utils/formatDateTime'
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import HomeQuickActions from '@/components/HomeQuickActions.vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { AppButton, AppSwitch, EmptyState, StatusBadge } from '@/components/ui'
import CourseTeachingByline from '@/components/course/CourseTeachingByline.vue'
import CourseThumb from '@/components/course/CourseThumb.vue'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'
import {
  INSTRUCTOR_DENSITY_VALUES,
  INSTRUCTOR_SORT_VALUES,
  ROLE_PREFERENCE_KEYS,
  useRolePreference,
  type InstructorDashboardDensity,
  type InstructorDashboardSort,
} from '@/utils/rolePreferences'
import type { Course, CourseOverview, InboxItem } from '@/types'

const { invoke } = useLocalApi()
const router = useRouter()
const { t } = useI18n()
const { roles } = useAccountStatus()

const overview = ref<CourseOverview[]>([])
/** Local course rows, for each course's teaching team. */
const coursesById = ref<Record<string, Course>>({})
const inboxCount = ref(0)
const loading = ref(true)
const showPreferences = ref(false)
const prefError = ref('')
const busyPref = ref<string | null>(null)

const densityPref = useRolePreference(ROLE_PREFERENCE_KEYS.INSTRUCTOR_DASHBOARD_DENSITY)
const sortPref = useRolePreference(ROLE_PREFERENCE_KEYS.INSTRUCTOR_DASHBOARD_SORT)
const showDraftsPref = useRolePreference(ROLE_PREFERENCE_KEYS.INSTRUCTOR_DASHBOARD_SHOW_DRAFTS)

const hasAnyOverride = computed(
  () => densityPref.isOverride.value || sortPref.isOverride.value || showDraftsPref.isOverride.value,
)
const prefsLoading = computed(
  () => densityPref.loading.value || sortPref.loading.value || showDraftsPref.loading.value,
)
const hasMultipleRoles = computed(() => roles.value.length > 1)

const totals = computed(() => ({
  courses: overview.value.length,
  published: overview.value.filter(c => c.status === 'published').length,
  enrollments: overview.value.reduce((n, c) => n + c.enrollment_count, 0),
  pendingReviews: overview.value.reduce((n, c) => n + c.pending_reviews, 0),
}))

const visibleCourses = computed(() => {
  const filtered = showDraftsPref.value.value
    ? overview.value.slice()
    : overview.value.filter(c => c.status === 'published')

  const sortBy = sortPref.value.value
  filtered.sort((a, b) => {
    if (sortBy === 'pending_reviews') {
      return b.pending_reviews - a.pending_reviews || a.title.localeCompare(b.title)
    }
    if (sortBy === 'enrollments') {
      return b.enrollment_count - a.enrollment_count || a.title.localeCompare(b.title)
    }
    if (sortBy === 'title') {
      return a.title.localeCompare(b.title)
    }
    return (b.last_activity ?? '').localeCompare(a.last_activity ?? '') || a.title.localeCompare(b.title)
  })
  return filtered
})

const hiddenDraftCount = computed(() =>
  showDraftsPref.value.value ? 0 : overview.value.filter(c => c.status !== 'published').length,
)

const cellPadding = computed(() =>
  densityPref.value.value === 'compact' ? 'px-3 py-2' : 'px-4 py-3',
)

async function runPref(id: string, action: () => Promise<void>) {
  busyPref.value = id
  prefError.value = ''
  try {
    await action()
  } catch (e) {
    prefError.value = String(e)
  } finally {
    busyPref.value = null
  }
}

async function resetAllPreferences() {
  await runPref('all', async () => {
    await Promise.all([densityPref.reset(), sortPref.reset(), showDraftsPref.reset()])
  })
}

onMounted(async () => {
  try {
    const [ov, inbox, courses] = await Promise.all([
      invoke<CourseOverview[]>('instructor_overview'),
      invoke<InboxItem[]>('instructor_inbox').catch(() => []),
      invoke<Course[]>('list_courses', { status: null }).catch(() => []),
    ])
    overview.value = ov
    coursesById.value = Object.fromEntries(courses.map(c => [c.id, c]))
    inboxCount.value = inbox.length
  } finally {
    loading.value = false
  }
})

function pct(c: CourseOverview): string {
  if (!c.enrollment_count) return '—'
  return `${Math.round((c.completed_count / c.enrollment_count) * 100)}%`
}

function score(c: CourseOverview): string {
  return c.avg_score === null ? '—' : `${Math.round(c.avg_score * 100)}%`
}
</script>

<template>
  <div class="space-y-6">
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div>
        <h1 class="page-title">{{ $t('instructor.dashboard.title') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">
          {{ $t('instructor.dashboard.subtitle') }}
        </p>
      </div>
      <div class="flex flex-wrap gap-2">
        <AppButton
          variant="outline"
          size="sm"
          :aria-expanded="showPreferences"
          aria-controls="instructor-dashboard-preferences"
          data-testid="instructor-prefs-toggle"
          @click="showPreferences = !showPreferences"
        >
          {{ $t('instructor.dashboard.preferences.toggle') }}
        </AppButton>
        <AppButton variant="outline" size="sm" @click="router.push('/instructor/inbox')">
          {{ $t('instructor.dashboard.inbox') }}
          <span v-if="inboxCount" class="ms-1.5 rounded-full bg-error px-1.5 text-[10px] font-bold text-white">
            {{ inboxCount }}
          </span>
        </AppButton>
        <HomeQuickActions teaching />
      </div>
    </div>

    <!-- Role-scoped instructor dashboard preferences -->
    <section
      v-if="showPreferences"
      id="instructor-dashboard-preferences"
      data-testid="instructor-prefs-panel"
      class="space-y-4 rounded-xl border border-border bg-card p-4 sm:p-5"
    >
      <div class="flex flex-wrap items-start justify-between gap-3">
        <div class="space-y-1">
          <div class="flex flex-wrap items-center gap-2">
            <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.dashboard.preferences.title') }}</h2>
            <PreferenceSourceBadge
              provenance="personal_preference"
              :label="$t('instructor.dashboard.preferences.scopeBadge')"
            />
          </div>
          <p class="text-xs text-muted-foreground">
            {{
              hasMultipleRoles
                ? $t('instructor.dashboard.preferences.multiRoleNote')
                : $t('instructor.dashboard.preferences.scopeNote')
            }}
          </p>
        </div>
        <AppButton
          v-if="hasAnyOverride"
          variant="ghost"
          size="xs"
          :loading="busyPref === 'all'"
          :disabled="!densityPref.available.value || !sortPref.available.value || !showDraftsPref.available.value"
          data-testid="instructor-prefs-reset-all"
          @click="resetAllPreferences"
        >
          {{ $t('instructor.dashboard.preferences.resetAll') }}
        </AppButton>
      </div>

      <p v-if="prefsLoading" role="status" class="text-xs text-muted-foreground" data-testid="instructor-prefs-loading">
        {{ $t('common.actions.loading') }}
      </p>

      <div class="grid gap-4 sm:grid-cols-3">
        <!-- Sort order -->
        <div class="space-y-2 rounded-lg border border-border p-3">
          <div class="flex flex-wrap items-center justify-between gap-1">
            <label for="instructor-sort-select" class="text-xs font-medium text-foreground">
              {{ $t('instructor.dashboard.preferences.sortLabel') }}
            </label>
            <PreferenceSourceBadge
              :provenance="sortPref.provenance.value"
              :label="t(`instructor.dashboard.preferences.provenance.${sortPref.provenance.value}`)"
              :show-reset="sortPref.isOverride.value"
              :reset-label="$t('instructor.dashboard.preferences.reset')"
              :resetting="busyPref === 'sort'"
              :reset-disabled="!sortPref.available.value"
              @reset="runPref('sort', () => sortPref.reset())"
            />
          </div>
          <select
            id="instructor-sort-select"
            :value="sortPref.value.value"
            :disabled="!sortPref.available.value || sortPref.saving.value"
            data-testid="instructor-sort-select"
            class="w-full min-h-10 rounded-lg border border-border bg-muted px-3 py-2 text-sm text-foreground focus:border-primary focus:outline-none disabled:opacity-60"
            @change="runPref('sort', () => sortPref.set(($event.target as HTMLSelectElement).value as InstructorDashboardSort))"
          >
            <option v-for="option in INSTRUCTOR_SORT_VALUES" :key="option" :value="option">
              {{ $t(`instructor.dashboard.preferences.sortOptions.${option}`) }}
            </option>
          </select>
        </div>

        <!-- Table density -->
        <div class="space-y-2 rounded-lg border border-border p-3">
          <div class="flex flex-wrap items-center justify-between gap-1">
            <label for="instructor-density-select" class="text-xs font-medium text-foreground">
              {{ $t('instructor.dashboard.preferences.densityLabel') }}
            </label>
            <PreferenceSourceBadge
              :provenance="densityPref.provenance.value"
              :label="t(`instructor.dashboard.preferences.provenance.${densityPref.provenance.value}`)"
              :show-reset="densityPref.isOverride.value"
              :reset-label="$t('instructor.dashboard.preferences.reset')"
              :resetting="busyPref === 'density'"
              :reset-disabled="!densityPref.available.value"
              @reset="runPref('density', () => densityPref.reset())"
            />
          </div>
          <select
            id="instructor-density-select"
            :value="densityPref.value.value"
            :disabled="!densityPref.available.value || densityPref.saving.value"
            data-testid="instructor-density-select"
            class="w-full min-h-10 rounded-lg border border-border bg-muted px-3 py-2 text-sm text-foreground focus:border-primary focus:outline-none disabled:opacity-60"
            @change="runPref('density', () => densityPref.set(($event.target as HTMLSelectElement).value as InstructorDashboardDensity))"
          >
            <option v-for="option in INSTRUCTOR_DENSITY_VALUES" :key="option" :value="option">
              {{ $t(`instructor.dashboard.preferences.densityOptions.${option}`) }}
            </option>
          </select>
        </div>

        <!-- Show drafts -->
        <div class="space-y-2 rounded-lg border border-border p-3">
          <div class="flex flex-wrap items-center justify-between gap-1">
            <span class="text-xs font-medium text-foreground">
              {{ $t('instructor.dashboard.preferences.showDraftsLabel') }}
            </span>
            <PreferenceSourceBadge
              :provenance="showDraftsPref.provenance.value"
              :label="t(`instructor.dashboard.preferences.provenance.${showDraftsPref.provenance.value}`)"
              :show-reset="showDraftsPref.isOverride.value"
              :reset-label="$t('instructor.dashboard.preferences.reset')"
              :resetting="busyPref === 'drafts'"
              :reset-disabled="!showDraftsPref.available.value"
              @reset="runPref('drafts', () => showDraftsPref.reset())"
            />
          </div>
          <div class="flex items-center gap-3 pt-1">
            <AppSwitch
              :model-value="showDraftsPref.value.value"
              :disabled="!showDraftsPref.available.value || showDraftsPref.saving.value"
              :label="$t('instructor.dashboard.preferences.showDraftsLabel')"
              data-testid="instructor-show-drafts-switch"
              @update:model-value="(next: boolean) => runPref('drafts', () => showDraftsPref.set(next))"
            />
            <span class="text-xs text-muted-foreground">
              {{ $t('instructor.dashboard.preferences.showDraftsHint') }}
            </span>
          </div>
        </div>
      </div>

      <p v-if="prefError" role="alert" class="text-xs text-destructive">{{ prefError }}</p>
    </section>

    <!-- Stat cards -->
    <div class="grid grid-cols-2 gap-2.5 sm:gap-4 lg:grid-cols-4">
      <div class="rounded-xl border border-border bg-card p-3.5 sm:p-5">
        <p class="text-xs text-muted-foreground">{{ $t('instructor.dashboard.statCourses') }}</p>
        <p class="mt-1 text-xl font-bold sm:text-2xl text-foreground">{{ totals.courses }}</p>
      </div>
      <div class="rounded-xl border border-border bg-card p-3.5 sm:p-5">
        <p class="text-xs text-muted-foreground">{{ $t('instructor.dashboard.statPublished') }}</p>
        <p class="mt-1 text-xl font-bold sm:text-2xl text-foreground">{{ totals.published }}</p>
      </div>
      <div class="rounded-xl border border-border bg-card p-3.5 sm:p-5">
        <p class="text-xs text-muted-foreground">{{ $t('instructor.dashboard.statEnrollments') }}</p>
        <p class="mt-1 text-xl font-bold sm:text-2xl text-primary">{{ totals.enrollments }}</p>
      </div>
      <button
        class="rounded-xl border border-border bg-card p-3.5 sm:p-5 text-start transition-colors hover:border-primary/50"
        @click="router.push('/instructor/inbox')"
      >
        <p class="text-xs text-muted-foreground">{{ $t('instructor.dashboard.statPendingReviews') }}</p>
        <p class="mt-1 text-xl font-bold sm:text-2xl" :class="totals.pendingReviews ? 'text-warning-text' : 'text-foreground'">
          {{ totals.pendingReviews }}
        </p>
      </button>
    </div>

    <!-- Course table -->
    <div v-if="loading" class="space-y-2">
      <div v-for="i in 4" :key="i" class="h-14 animate-pulse rounded-lg bg-muted-foreground/8" />
    </div>

    <EmptyState
      illustration="books"
      v-else-if="!overview.length"
      :title="$t('instructor.dashboard.emptyTitle')"
      :description="$t('instructor.dashboard.emptyDesc')"
    >
      <template #action>
        <AppButton @click="router.push('/instructor/composer/new?kind=course')">{{ $t('instructor.dashboard.compose') }}</AppButton>
      </template>
    </EmptyState>

    <div v-else class="space-y-2">
      <div
        v-if="hiddenDraftCount > 0"
        data-testid="instructor-hidden-drafts-note"
        class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs text-muted-foreground"
      >
        <span>{{ $t('instructor.dashboard.preferences.draftsHiddenNotice', { count: hiddenDraftCount }, hiddenDraftCount) }}</span>
        <AppButton
          variant="ghost"
          size="xs"
          @click="runPref('drafts', () => showDraftsPref.reset())"
        >
          {{ $t('instructor.dashboard.preferences.showDraftsAction') }}
        </AppButton>
      </div>

      <EmptyState
        v-if="!visibleCourses.length"
        :title="$t('instructor.dashboard.preferences.noPublishedTitle')"
        :description="$t('instructor.dashboard.preferences.noPublishedDesc')"
      />

      <!-- Phone: one row per course, cover first -->
      <ul v-if="visibleCourses.length" class="space-y-2 lg:hidden" data-testid="instructor-course-list">
        <li
          v-for="c in visibleCourses"
          :key="c.course_id"
          class="pressable relative flex w-full min-w-0 items-center gap-3 rounded-xl border border-border bg-card p-2.5 text-start"
          data-testid="instructor-course-card"
        >
          <CourseThumb :course="coursesById[c.course_id] ?? { id: c.course_id, kind: c.kind }" class="w-[104px]" rounded="sm" />
          <div class="min-w-0 flex-1">
            <RouterLink
              :to="`/instructor/courses/${c.course_id}/learners`"
              class="block truncate text-sm font-semibold text-foreground after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-inset focus-visible:after:ring-ring"
            >{{ c.title }}</RouterLink>
            <CourseTeachingByline v-if="coursesById[c.course_id]" :course="coursesById[c.course_id]!" />
            <span class="mt-0.5 block truncate text-xs text-muted-foreground">{{ c.enrollment_count
              ? $t('instructor.dashboard.rowEnrolledDone', { count: c.enrollment_count, done: pct(c) })
              : $t('instructor.dashboard.rowEnrolled', { count: c.enrollment_count }) }}</span>
            <span class="mt-1.5 flex flex-wrap items-center gap-1.5 text-xs">
              <StatusBadge :status="c.status" />
              <span v-if="c.pending_reviews" class="rounded-full bg-warning/15 px-2 py-0.5 font-semibold text-warning-text">{{ $t('instructor.dashboard.rowToReview', { count: c.pending_reviews }) }}</span>
            </span>
          </div>
        </li>
      </ul>
      <div v-if="visibleCourses.length" class="hidden overflow-x-auto rounded-xl border border-border bg-card lg:block">
        <table class="w-full text-sm" :data-density="densityPref.value.value">
          <thead>
            <tr class="border-b border-border text-start text-xs text-muted-foreground">
              <th :class="cellPadding" class="font-medium">{{ $t('instructor.dashboard.colCourse') }}</th>
              <th :class="cellPadding" class="font-medium">{{ $t('instructor.dashboard.colStatus') }}</th>
              <th :class="cellPadding" class="font-medium text-end">{{ $t('instructor.dashboard.colEnrolled') }}</th>
              <th :class="cellPadding" class="font-medium text-end">{{ $t('instructor.dashboard.colCompletion') }}</th>
              <th :class="cellPadding" class="font-medium text-end">{{ $t('instructor.dashboard.colAvgScore') }}</th>
              <th :class="cellPadding" class="font-medium text-end">{{ $t('instructor.dashboard.colReviews') }}</th>
              <th :class="cellPadding" class="font-medium">{{ $t('instructor.dashboard.colLastActivity') }}</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="c in visibleCourses"
              :key="c.course_id"
              data-testid="instructor-course-row"
              class="cursor-pointer border-b border-border/50 last:border-0 hover:bg-muted/20"
              @click="router.push(`/instructor/courses/${c.course_id}/learners`)"
            >
              <td :class="cellPadding">
                <div class="flex min-w-0 items-center gap-3">
                  <CourseThumb :course="coursesById[c.course_id] ?? { id: c.course_id, kind: c.kind }" class="w-24" rounded="sm" />
                  <div class="min-w-0">
                    <span class="font-medium text-foreground">{{ c.title }}</span>
                    <span class="ms-2 rounded-full bg-muted px-1.5 py-0.5 text-[10px] uppercase text-muted-foreground">{{ c.kind }}</span>
                    <div v-if="coursesById[c.course_id]" class="mt-0.5 text-xs text-muted-foreground">
                      <CourseTeachingByline :course="coursesById[c.course_id]!" />
                    </div>
                  </div>
                </div>
              </td>
              <td :class="cellPadding"><StatusBadge :status="c.status" /></td>
              <td :class="cellPadding" class="text-end">{{ c.enrollment_count }}</td>
              <td :class="cellPadding" class="text-end">{{ pct(c) }}</td>
              <td :class="cellPadding" class="text-end">{{ score(c) }}</td>
              <td :class="cellPadding" class="text-end">
                <span v-if="c.pending_reviews" class="rounded-full bg-warning/15 px-2 py-0.5 text-xs font-semibold text-warning-text">
                  {{ c.pending_reviews }}
                </span>
                <span v-else class="text-muted-foreground">—</span>
              </td>
              <td :class="cellPadding" class="text-xs text-muted-foreground">{{ formatDateTime(c.last_activity, $i18n.locale) || '—' }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </div>
</template>
