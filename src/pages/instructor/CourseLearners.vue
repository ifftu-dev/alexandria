<script setup lang="ts">
// Per-learner drill-down for one authored course.
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { formatDateTime } from '@/utils/formatDateTime'
import { learnerCodes } from '@/utils/learnerCode'
import LearnerName from '@/components/profile/LearnerName.vue'
import { EmptyState, StatusBadge } from '@/components/ui'
import type { Course, CourseLearner } from '@/types'

const { invoke } = useLocalApi()
const route = useRoute()
const { locale } = useI18n()

const courseId = route.params.id as string
const course = ref<Course | null>(null)
const learners = ref<CourseLearner[]>([])
const loading = ref(true)
const error = ref('')

onMounted(async () => {
  try {
    ;[course.value, learners.value] = await Promise.all([
      invoke<Course>('get_course', { courseId }),
      invoke<CourseLearner[]>('instructor_course_learners', { courseId }),
    ])
  } catch (e) {
    error.value = String(e)
  } finally {
    loading.value = false
  }
})

const codes = computed(() => learnerCodes(learners.value.flatMap(l => l.learner_did ?? [])))
const codeOf = (learner: CourseLearner) => codes.value.get(learner.learner_did ?? '')

function percent(learner: CourseLearner): number {
  return learner.total_elements ? Math.round((learner.completed_elements / learner.total_elements) * 100) : 0
}

function hours(seconds: number): string {
  if (seconds < 3600) return `${Math.round(seconds / 60)}m`
  return `${(seconds / 3600).toFixed(1)}h`
}
</script>

<template>
  <div class="space-y-6">
    <div>
      <p class="page-back text-xs uppercase tracking-wide text-muted-foreground">{{ $t('instructor.courseLearners.eyebrow') }}</p>
      <h1 class="text-xl font-bold text-foreground sm:text-2xl">{{ course?.title ?? $t('instructor.courseLearners.fallbackTitle') }}</h1>
    </div>

    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>

    <div v-else-if="loading" class="space-y-2">
      <div v-for="i in 4" :key="i" class="h-12 animate-pulse rounded-lg bg-muted-foreground/8" />
    </div>

    <EmptyState
      illustration="network"
      v-else-if="!learners.length"
      :title="$t('instructor.courseLearners.emptyTitle')"
      :description="$t('instructor.courseLearners.emptyDesc')"
    />

    <template v-else>
    <ul class="divide-y divide-border rounded-xl border border-border bg-card lg:hidden">
      <li v-for="l in learners" :key="l.enrollment_id" class="space-y-2 px-4 py-3">
        <div class="flex items-start justify-between gap-3">
          <LearnerName class="min-w-0 break-words text-sm" :name="l.display_name" :did="l.learner_did" :code="codeOf(l)" />
          <StatusBadge :status="l.enrollment_status" />
        </div>
        <div class="flex items-center gap-3">
          <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-muted">
            <div class="h-full rounded-full bg-primary" :style="{ width: `${percent(l)}%` }" />
          </div>
          <span class="text-xs font-medium tabular-nums text-foreground">{{ percent(l) }}%</span>
        </div>
        <p class="flex flex-wrap gap-x-3 text-xs text-muted-foreground">
          <span v-if="l.avg_score !== null">{{ $t('instructor.courseLearners.colAvgScore') }} {{ Math.round(l.avg_score * 100) }}%</span>
          <span>{{ $t('instructor.courseLearners.colTimeSpent') }} {{ hours(l.time_spent_seconds) }}</span>
          <span v-if="l.last_activity">{{ formatDateTime(l.last_activity, locale) }}</span>
        </p>
      </li>
    </ul>
    <div class="hidden overflow-x-auto rounded-xl border border-border bg-card lg:block">
      <table class="w-full text-sm">
        <thead>
          <tr class="border-b border-border text-start text-xs text-muted-foreground">
            <th class="px-4 py-3 font-medium">{{ $t('instructor.courseLearners.colLearner') }}</th>
            <th class="px-4 py-3 font-medium">{{ $t('instructor.courseLearners.colStatus') }}</th>
            <th class="px-4 py-3 font-medium text-end">{{ $t('instructor.courseLearners.colProgress') }}</th>
            <th class="px-4 py-3 font-medium text-end">{{ $t('instructor.courseLearners.colAvgScore') }}</th>
            <th class="px-4 py-3 font-medium text-end">{{ $t('instructor.courseLearners.colTimeSpent') }}</th>
            <th class="px-4 py-3 font-medium">{{ $t('instructor.courseLearners.colLastActivity') }}</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="l in learners" :key="l.enrollment_id" class="border-b border-border/50 last:border-0">
            <td class="px-4 py-3">
              <LearnerName :name="l.display_name" :did="l.learner_did" :code="codeOf(l)" />
            </td>
            <td class="px-4 py-3"><StatusBadge :status="l.enrollment_status" /></td>
            <td class="px-4 py-3 text-end">
              {{ l.completed_elements }}/{{ l.total_elements }}
              <span class="text-xs text-muted-foreground">
                ({{ percent(l) }}%)
              </span>
            </td>
            <td class="px-4 py-3 text-end">
              {{ l.avg_score === null ? '—' : `${Math.round(l.avg_score * 100)}%` }}
            </td>
            <td class="px-4 py-3 text-end">{{ hours(l.time_spent_seconds) }}</td>
            <td class="px-4 py-3 text-xs text-muted-foreground">{{ formatDateTime(l.last_activity, locale) || '—' }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    </template>
  </div>
</template>
