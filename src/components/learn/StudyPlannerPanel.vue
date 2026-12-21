<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import {
  PLANNER_DAILY_GOAL_OPTIONS,
  STUDY_DAYS,
  STUDY_PACES,
  type StudyDay,
} from '@/composables/learningPersonalizationRegistry'
import { useLearningPersonalization } from '@/composables/useLearningPersonalization'
import { buildStudyPlan, type CourseStudySnapshot } from '@/composables/useLearningInsights'

const props = defineProps<{
  preferencesOnly?: boolean
  snapshots: readonly CourseStudySnapshot[]
  loading?: boolean
  error?: string | null
}>()

const emit = defineEmits<{
  (e: 'retry'): void
}>()

const { t } = useI18n()
const prefs = useLearningPersonalization()

const plan = computed(() =>
  buildStudyPlan(
    props.snapshots,
    prefs.plannerDailyGoalMinutes.value,
    prefs.plannerStudyDays.value,
    prefs.plannerPace.value,
  ),
)

function toggleStudyDay(day: StudyDay) {
  const current = prefs.plannerStudyDays.value
  const exists = current.includes(day)
  if (exists && current.length === 1) return
  const next = exists ? current.filter(d => d !== day) : [...current, day]
  void prefs.setPlannerStudyDays(next)
}
</script>

<template>
  <section class="card space-y-5 p-4 sm:p-5" data-study-planner>
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-foreground">{{ t('learn.planner.title') }}</h2>
        <p class="text-xs text-muted-foreground">{{ t('learn.planner.subtitle') }}</p>
      </div>
      <AppButton
        variant="ghost"
        size="sm"
        data-reset-planner
        :disabled="prefs.settingsUnavailable.value || !prefs.isPlannerModified.value"
        @click="prefs.resetPlanner()"
      >
        {{ t('learn.personalization.resetDefaults') }}
      </AppButton>
    </div>

    <p
      v-if="prefs.settingsUnavailable.value"
      data-settings-unavailable
      role="status"
      class="rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs text-muted-foreground"
    >
      {{ t('learn.personalization.settingsUnavailable') }}
    </p>
    <div
      v-if="prefs.writeError.value"
      data-settings-write-error
      role="alert"
      class="flex items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
    >
      <span>{{ t('learn.personalization.saveFailed') }}</span>
      <AppButton variant="ghost" size="sm" @click="prefs.clearWriteError()">
        {{ t('learn.package.dismiss') }}
      </AppButton>
    </div>

    <!-- Personalization controls -->
    <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
      <fieldset class="space-y-2">
        <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('learn.planner.dailyGoalLabel') }}
        </legend>
        <div class="flex flex-wrap gap-1.5">
          <button
            v-for="mins in PLANNER_DAILY_GOAL_OPTIONS"
            :key="mins"
            type="button"
            :aria-pressed="prefs.plannerDailyGoalMinutes.value === mins"
            class="pressable min-h-9 rounded-lg border [overflow-wrap:anywhere] px-3 py-1.5 text-xs font-medium transition-colors duration-(--duration-fast)"
            :class="prefs.plannerDailyGoalMinutes.value === mins
              ? 'border-primary bg-primary/10 text-primary-text'
              : 'border-border bg-card text-foreground hover:bg-muted/40'"
            @click="prefs.setPlannerDailyGoalMinutes(mins)"
          >
            {{ t('learn.player.minutes', { count: mins }) }}
          </button>
        </div>
      </fieldset>

      <fieldset class="space-y-2">
        <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('learn.planner.paceLabel') }}
        </legend>
        <div class="grid grid-cols-3 gap-1.5">
          <button
            v-for="pace in STUDY_PACES"
            :key="pace"
            type="button"
            :aria-pressed="prefs.plannerPace.value === pace"
            class="pressable min-h-9 rounded-lg border [overflow-wrap:anywhere] px-2.5 py-1.5 text-xs font-medium transition-colors duration-(--duration-fast)"
            :class="prefs.plannerPace.value === pace
              ? 'border-primary bg-primary/10 text-primary-text'
              : 'border-border bg-card text-foreground hover:bg-muted/40'"
            @click="prefs.setPlannerPace(pace)"
          >
            {{ t(`learn.planner.paces.${pace}`) }}
          </button>
        </div>
      </fieldset>
    </div>

    <fieldset class="space-y-2">
      <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
        {{ t('learn.planner.studyDaysLabel') }}
      </legend>
      <div class="grid grid-cols-4 gap-1.5 sm:grid-cols-7">
        <button
          v-for="day in STUDY_DAYS"
          :key="day"
          type="button"
          :aria-pressed="prefs.plannerStudyDays.value.includes(day)"
          class="pressable min-h-9 rounded-lg border [overflow-wrap:anywhere] px-1 py-1.5 text-center text-xs font-medium transition-colors duration-(--duration-fast)"
          :class="prefs.plannerStudyDays.value.includes(day)
            ? 'border-primary bg-primary/10 text-primary-text'
            : 'border-border bg-card text-muted-foreground hover:bg-muted/40'"
          @click="toggleStudyDay(day)"
        >
          {{ t(`learn.planner.days.${day}`) }}
        </button>
      </div>
    </fieldset>

    <template v-if="!preferencesOnly">
      <!-- Summary metrics -->
      <div class="grid grid-cols-2 gap-3 sm:grid-cols-3">
        <div class="rounded-lg border border-border bg-muted/20 p-3">
          <p class="text-[11px] text-muted-foreground">{{ t('learn.planner.weeklyTarget') }}</p>
          <p class="mt-0.5 text-base font-semibold tabular-nums text-foreground">
            {{ t('learn.player.minutes', { count: plan.weeklyTargetMinutes }) }}
          </p>
        </div>
        <div class="rounded-lg border border-border bg-muted/20 p-3">
          <p class="text-[11px] text-muted-foreground">{{ t('learn.planner.remainingLessons') }}</p>
          <p class="mt-0.5 text-base font-semibold tabular-nums text-foreground">
            {{ plan.totalRemainingLessons }}
          </p>
        </div>
        <div class="col-span-2 rounded-lg border border-border bg-muted/20 p-3 sm:col-span-1">
          <p class="text-[11px] text-muted-foreground">{{ t('learn.planner.estimatedHorizon') }}</p>
          <p class="mt-0.5 text-base font-semibold tabular-nums text-foreground">
            {{ plan.estimatedWeeks > 0 ? t('learn.planner.weeksCount', { count: plan.estimatedWeeks }) : t('learn.planner.allCaughtUp') }}
          </p>
        </div>
      </div>

      <!-- Real course schedule slices -->
      <div v-if="error" data-planner-error role="alert" class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-destructive">
        <span>{{ t('learn.planner.loadFailed') }}</span>
        <AppButton variant="outline" size="sm" @click="emit('retry')">
          {{ t('common.actions.retry') }}
        </AppButton>
      </div>

      <div v-else-if="loading" class="space-y-2">
        <div class="h-14 animate-pulse rounded-lg bg-muted/30" />
        <div class="h-14 animate-pulse rounded-lg bg-muted/30" />
      </div>

      <div v-else-if="plan.slices.length === 0" class="rounded-lg border border-dashed border-border p-4 text-sm text-muted-foreground">
        {{ t('learn.planner.emptyCourses') }}
      </div>

      <ul v-else class="space-y-2.5">
        <li
          v-for="slice in plan.slices"
          :key="slice.courseId"
          class="flex flex-col justify-between gap-3 rounded-lg border border-border bg-card/60 p-3 sm:flex-row sm:items-center"
        >
          <div class="min-w-0 space-y-0.5">
            <p class="truncate text-sm font-semibold text-foreground">{{ slice.courseTitle }}</p>
            <p class="text-xs text-muted-foreground">
              {{ t('learn.planner.courseEstimate', { lessons: slice.remainingLessons, minutes: slice.remainingMinutes, days: slice.plannedDays }) }}
            </p>
            <p v-if="slice.nextElementTitle" class="truncate text-xs text-muted-foreground">
              {{ t('learn.planner.nextLesson', { title: slice.nextElementTitle }) }}
            </p>
          </div>
          <router-link
            v-if="slice.nextElementId"
            class="pressable inline-flex shrink-0 items-center justify-center rounded-lg bg-primary/10 px-3 py-2 text-xs font-medium text-primary-text hover:bg-primary/20"
            :to="{ name: 'learn', params: { id: slice.courseId }, query: { element: slice.nextElementId } }"
          >
            {{ t('learn.planner.resumeLesson') }}
          </router-link>
        </li>
      </ul>
    </template>
  </section>
</template>
