<script setup lang="ts">
// My learning: the course to carry on with, then every course and tutorial in
// progress, practice, and the way to finished ones.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, EmptyState } from '@/components/ui'
import CourseThumb from '@/components/course/CourseThumb.vue'
import HomeContinueLearning from '@/components/course/HomeContinueLearning.vue'
import WorkspaceContext from '@/components/workspaces/WorkspaceContext.vue'
import HubList from './HubList.vue'
import HubRow from './HubRow.vue'
import { useCourseTimings } from '@/composables/useCourseTimings'
import { useLocalApi } from '@/composables/useLocalApi'
import { getDestination } from '@/composables/useNavigationLayout'
import { useSettings } from '@/composables/useSettings'
import { useWorkspaces } from '@/composables/useWorkspaces'
import { formatLength, lengthKind } from '@/utils/courseLength'
import { isInProgress, latestEnrollments, progressOf, resumeSlides } from '@/utils/resumeSlides'
import type { Course, Enrollment } from '@/types'

defineEmits<{ browse: [] }>()

const { t } = useI18n()
const { invoke } = useLocalApi()
const { timingFor, refresh: refreshTimings } = useCourseTimings()
const { activeWorkspaceId, includesCourse } = useWorkspaces()

const enrollments = ref<Enrollment[]>([])
const courses = ref<ReadonlyMap<string, Course>>(new Map())
const loading = ref(true)
const failed = ref(false)

async function load() {
  loading.value = true
  failed.value = false
  try {
    const [, taken, all] = await Promise.all([
      useSettings().initialize(),
      invoke<Enrollment[]>('list_enrollments'),
      invoke<Course[]>('list_courses'),
      refreshTimings(),
    ])
    enrollments.value = latestEnrollments(taken)
    courses.value = new Map(all.map((course) => [course.id, course]))
  } catch {
    failed.value = true
  } finally {
    loading.value = false
  }
}
onMounted(load)

const shown = computed(() => enrollments.value.filter((e) => includesCourse(e.course_id)))
const slides = computed(() => resumeSlides(shown.value, courses.value, timingFor))

function rowsOf(kind: 'course' | 'tutorial') {
  return shown.value.filter(isInProgress).flatMap((enrollment) => {
    const course = courses.value.get(enrollment.course_id)
    if (!course || lengthKind(course.kind) !== kind) return []
    const progress = progressOf(enrollment, timingFor(course.id))
    const detail = !progress?.started || progress.percent === null
      ? t('courses.progress.notStarted')
      : [
          t('courses.progress.percent', { percent: progress.percent }),
          ...progress.remaining_seconds > 0 ? [t('courses.progress.left', { time: formatLength(progress.remaining_seconds, kind, t) })] : [],
        ].join(' · ')
    return [{ id: enrollment.id, course, detail }]
  })
}
const groups = computed(() => [
  { key: 'courses', title: t('courses.index.filterCourses'), rows: rowsOf('course') },
  { key: 'tutorials', title: t('courses.index.filterTutorials'), rows: rowsOf('tutorial') },
].filter((group) => group.rows.length))
</script>

<template>
  <div class="mx-auto max-w-3xl space-y-6">
    <div v-if="loading" class="space-y-3" aria-busy="true">
      <div v-for="i in 3" :key="i" class="h-20 animate-pulse rounded-xl bg-muted" />
    </div>
    <div v-else-if="failed" role="alert" class="py-10 text-center">
      <p class="mb-3 text-sm text-muted-foreground">{{ t('common.pageLoadFailed') }}</p>
      <AppButton variant="outline" @click="load">{{ t('common.actions.retry') }}</AppButton>
    </div>
    <template v-else>
      <WorkspaceContext v-if="enrollments.length" class="mb-0" :shown="shown.length" :total="enrollments.length" />
      <section v-if="slides.length" class="highlight-fill rounded-2xl bg-card p-4 [overflow-wrap:anywhere]" aria-labelledby="home-continue-heading" data-testid="learn-resume">
        <HomeContinueLearning :key="activeWorkspaceId" :slides="slides" show-progress />
      </section>
      <EmptyState
        v-if="!groups.length"
        illustration="books"
        data-testid="learn-empty"
        :title="t('courses.dashboard.emptyTitle')"
        :description="t('courses.dashboard.emptyBody')"
      >
        <template #action>
          <AppButton @click="$emit('browse')">{{ t('courses.dashboard.browseCourses') }}</AppButton>
        </template>
      </EmptyState>
      <HubList v-for="group in groups" :key="group.key" :title="group.title" :data-testid="`learn-${group.key}`">
        <HubRow v-for="row in group.rows" :key="row.id" :to="`/learn/${row.course.id}`" :title="row.course.title" :detail="row.detail">
          <template #lead><CourseThumb :course="row.course" class="w-20" /></template>
        </HubRow>
      </HubList>
      <HubList>
        <HubRow
          to="/learning/notebook"
          :title="t('nav.learn.practiceTitle')"
          :detail="t('nav.learn.practiceDesc')"
          icon="M4 4v6h6M20 20v-6h-6M20 9A8 8 0 006 5.3L4 10m16 4-2 4.7A8 8 0 014 15"
          data-testid="learn-practice"
        />
        <HubRow
          v-if="enrollments.length"
          to="/learning"
          :title="t('nav.learn.allTitle')"
          :detail="t('nav.learn.allDesc')"
          :icon="getDestination('credentials')!.icon"
          data-testid="learn-all"
        />
        <HubRow
          to="/live"
          :title="t('nav.learn.liveTitle')"
          :detail="t('nav.learn.liveDesc')"
          :icon="getDestination('live')!.icon"
          data-testid="learn-live"
        />
      </HubList>
    </template>
  </div>
</template>
