<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import AppSwitch from '@/components/ui/AppSwitch.vue'
import { ANALYTICS_WINDOW_OPTIONS } from '@/composables/learningPersonalizationRegistry'
import { useLearningPersonalization } from '@/composables/useLearningPersonalization'
import { buildLearningAnalytics, buildStudyPlan, type CourseStudySnapshot } from '@/composables/useLearningInsights'

const props = defineProps<{
  preferencesOnly?: boolean
  snapshots: readonly CourseStudySnapshot[]
  recallCount: number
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

const analytics = computed(() =>
  buildLearningAnalytics(
    props.snapshots,
    props.recallCount,
    prefs.analyticsWindowDays.value,
    plan.value.weeklyTargetMinutes,
  ),
)
</script>

<template>
  <section class="card space-y-5 p-4 sm:p-5" data-learning-analytics>
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-foreground">{{ t('learn.analytics.title') }}</h2>
        <p class="text-xs text-muted-foreground">{{ t('learn.analytics.subtitle') }}</p>
      </div>
      <AppButton
        variant="ghost"
        size="sm"
        data-reset-analytics
        :disabled="prefs.settingsUnavailable.value || !prefs.isAnalyticsModified.value"
        @click="prefs.resetAnalytics()"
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

    <!-- Analytics personalization controls -->
    <div class="space-y-3">
      <fieldset class="space-y-2">
        <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('learn.analytics.windowLabel') }}
        </legend>
        <div class="grid grid-cols-3 gap-1.5">
          <button
            v-for="days in ANALYTICS_WINDOW_OPTIONS"
            :key="days"
            type="button"
            :aria-pressed="prefs.analyticsWindowDays.value === days"
            class="pressable min-h-9 rounded-lg border [overflow-wrap:anywhere] px-2.5 py-1.5 text-xs font-medium transition-colors duration-(--duration-fast)"
            :class="prefs.analyticsWindowDays.value === days
              ? 'border-primary bg-primary/10 text-primary-text'
              : 'border-border bg-card text-foreground hover:bg-muted/40'"
            @click="prefs.setAnalyticsWindowDays(days)"
          >
            {{ t('learn.analytics.windowDays', { count: days }) }}
          </button>
        </div>
      </fieldset>

      <div class="grid grid-cols-1 gap-2.5 sm:grid-cols-2">
        <div class="flex items-center justify-between gap-3 rounded-lg border border-border bg-card/60 p-3">
          <div class="min-w-0">
            <p class="text-xs font-medium text-foreground">{{ t('learn.analytics.showPaceLabel') }}</p>
          </div>
          <AppSwitch
            :model-value="prefs.analyticsShowPace.value"
            :label="t('learn.analytics.showPaceLabel')"
            @update:model-value="prefs.setAnalyticsShowPace"
          />
        </div>
        <div class="flex items-center justify-between gap-3 rounded-lg border border-border bg-card/60 p-3">
          <div class="min-w-0">
            <p class="text-xs font-medium text-foreground">{{ t('learn.analytics.showRetentionLabel') }}</p>
          </div>
          <AppSwitch
            :model-value="prefs.analyticsShowRetention.value"
            :label="t('learn.analytics.showRetentionLabel')"
            @update:model-value="prefs.setAnalyticsShowRetention"
          />
        </div>
      </div>
    </div>

    <template v-if="!preferencesOnly">
      <!-- Real-data summary cards -->
      <div v-if="error" data-analytics-error role="alert" class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-destructive">
        <span>{{ t('learn.analytics.loadFailed') }}</span>
        <AppButton variant="outline" size="sm" @click="emit('retry')">
          {{ t('common.actions.retry') }}
        </AppButton>
      </div>

      <div v-else-if="loading" class="grid grid-cols-2 gap-3 sm:grid-cols-4">
        <div v-for="i in 4" :key="i" class="h-16 animate-pulse rounded-lg bg-muted/30" />
      </div>

      <template v-else>
        <div class="grid grid-cols-2 gap-3 sm:grid-cols-4">
          <div class="rounded-lg border border-border bg-muted/20 p-3">
            <p class="text-[11px] text-muted-foreground">{{ t('learn.analytics.activeCourses') }}</p>
            <p class="mt-0.5 text-lg font-bold tabular-nums text-foreground">{{ analytics.activeCourses }}</p>
          </div>
          <div class="rounded-lg border border-border bg-muted/20 p-3">
            <p class="text-[11px] text-muted-foreground">{{ t('learn.analytics.completedCourses') }}</p>
            <p class="mt-0.5 text-lg font-bold tabular-nums text-foreground">{{ analytics.completedCourses }}</p>
          </div>
          <div class="rounded-lg border border-border bg-muted/20 p-3">
            <p class="text-[11px] text-muted-foreground">{{ t('learn.analytics.lessonsInWindow', { count: analytics.windowDays }) }}</p>
            <p class="mt-0.5 text-lg font-bold tabular-nums text-foreground">{{ analytics.windowCompletedLessons }}</p>
          </div>
          <div class="rounded-lg border border-border bg-muted/20 p-3">
            <p class="text-[11px] text-muted-foreground">{{ t('learn.analytics.studyTime', { count: analytics.windowDays }) }}</p>
            <p class="mt-0.5 text-lg font-bold tabular-nums text-foreground">
              {{ t('learn.analytics.estimatedMinutes', { count: analytics.windowCompletedMinutes }) }}
            </p>
          </div>
        </div>

        <!-- Optional pace forecast block -->
        <div
          v-if="prefs.analyticsShowPace.value"
          data-analytics-pace
          class="space-y-2 rounded-lg border border-border bg-card/60 p-3"
        >
          <div class="flex items-center justify-between text-xs">
            <span class="font-medium text-foreground">{{ t('learn.analytics.paceTitle') }}</span>
            <span class="font-semibold tabular-nums text-primary">{{ analytics.paceAttainmentPercent }}%</span>
          </div>
          <div class="h-2 w-full overflow-hidden rounded-full bg-muted/40">
            <div
              class="analytics-bar h-full rounded-full bg-primary"
              :style="{ width: `${analytics.paceAttainmentPercent}%` }"
            />
          </div>
          <p class="text-xs text-muted-foreground">
            {{ t('learn.analytics.paceSummary', { completed: analytics.windowCompletedMinutes, target: analytics.windowTargetMinutes, days: analytics.windowDays }) }}
          </p>
        </div>

        <!-- Optional mastery & retention block -->
        <div
          v-if="prefs.analyticsShowRetention.value"
          data-analytics-retention
          class="space-y-3 rounded-lg border border-border bg-card/60 p-3"
        >
          <div class="flex flex-wrap items-center justify-between gap-2 text-xs">
            <span class="font-medium text-foreground">{{ t('learn.analytics.retentionTitle') }}</span>
            <span class="text-muted-foreground">
              {{ analytics.averageScorePercent !== null
                ? t('learn.analytics.averageScore', { score: analytics.averageScorePercent, count: analytics.scoredAssessments })
                : t('learn.analytics.noScoresYet') }}
            </span>
          </div>

          <p class="text-xs text-muted-foreground">
            {{ t('learn.analytics.recallSaved', { count: analytics.recallQueueCount }) }}
          </p>

          <div v-if="analytics.courseBreakdowns.length > 0" class="space-y-2 pt-1">
            <div
              v-for="course in analytics.courseBreakdowns"
              :key="course.courseId"
              class="space-y-1"
            >
              <div class="flex items-center justify-between gap-2 text-xs">
                <span class="truncate font-medium text-foreground">{{ course.courseTitle }}</span>
                <span class="shrink-0 tabular-nums text-muted-foreground">
                  {{ course.completedElements }}/{{ course.totalElements }} ({{ course.progressPercent }}%)
                </span>
              </div>
              <div class="h-1.5 w-full overflow-hidden rounded-full bg-muted/40">
                <div
                  class="analytics-bar h-full rounded-full"
                  :class="course.progressPercent === 100 ? 'bg-success' : 'bg-primary'"
                  :style="{ width: `${course.progressPercent}%` }"
                />
              </div>
            </div>
          </div>
        </div>
      </template>
    </template>
  </section>
</template>

<style scoped>
.analytics-bar {
  transition: width var(--duration-emphasis) var(--ease-settle);
}
</style>
