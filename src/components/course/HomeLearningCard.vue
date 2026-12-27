<script setup lang="ts">
// A course or tutorial on Home: the cover with its length and, once started,
// its progress bar; the title; then progress ("42% · 5h 40m left"), or what
// there is to say before starting; and the enrolment date where there is one.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Course, CourseTiming, Enrollment } from '@/types'
import { sanitizeSvg } from '@/utils/sanitize'
import { fallbackCourseCover } from '@/utils/courseCover'
import { lengthKind } from '@/utils/courseLength'
import CourseTeachingByline from './CourseTeachingByline.vue'
import CoverOverlays from './CoverOverlays.vue'
import CourseProgressLine from './CourseProgressLine.vue'

const props = withDefaults(defineProps<{
  course: Course
  timing: CourseTiming | null
  enrollment?: Enrollment | null
  /** The cover's progress bar; Home's widget option can turn it off. */
  progressBar?: boolean
}>(), { enrollment: null, progressBar: true })

const { t, locale } = useI18n()
const kind = computed(() => lengthKind(props.course.kind))
// Enrolled content opens in the player; the rest opens its page (tutorials
// have no page of their own, so they open in the player too).
const to = computed(() =>
  props.enrollment || kind.value === 'tutorial' ? `/learn/${props.course.id}` : `/courses/${props.course.id}`,
)
const lessons = computed(() => props.timing?.element_count ?? 0)
const enrolledOn = computed(() => {
  const at = props.enrollment?.enrolled_at
  if (!at) return null
  const date = new Date(at)
  return Number.isNaN(date.getTime()) ? null : date.toLocaleDateString(locale.value, { day: 'numeric', month: 'short', year: 'numeric' })
})
</script>

<template>
  <article class="home-card pressable group" data-testid="home-learning-card">
    <div class="home-card__cover">
      <div v-if="course.thumbnail_svg" class="home-card__art" v-html="sanitizeSvg(course.thumbnail_svg)" />
      <div v-else class="home-card__art" v-html="sanitizeSvg(fallbackCourseCover(course))" />
      <CoverOverlays :kind="kind" :timing="timing" :progress-bar="progressBar" />
    </div>
    <div class="home-card__body">
      <h3 class="home-card__title"><router-link :to="to" class="course-card-link">{{ course.title }}</router-link></h3>
      <CourseTeachingByline :course="course" />
      <CourseProgressLine class="home-card__meta" :kind="kind" :timing="timing">
        <p class="home-card__meta">
          {{ enrollment || kind === 'tutorial' || lessons === 0
            ? t('courses.progress.notStarted')
            : t('courses.progress.lessons', { count: lessons }, lessons) }}
        </p>
      </CourseProgressLine>
      <p v-if="enrolledOn" class="home-card__enrolled">
        {{ t('dashboard.home.enrolledOn', { date: enrolledOn }) }}
      </p>
    </div>
  </article>
</template>

<style scoped>
.home-card {
  position: relative;
  display: flex;
  flex-direction: column;
  height: 100%;
  overflow: hidden;
  border-radius: 0.875rem;
  background: var(--app-card);
  border: 1px solid color-mix(in srgb, var(--app-border) 60%, transparent);
  color: inherit;
  text-decoration: none;
  --press-scale: 0.985;
}
@media (hover: hover) {
  .home-card:hover {
    border-color: color-mix(in srgb, var(--app-primary) 35%, var(--app-border));
  }
}
/* WebKit drops :active when a press lands on a clipped child; these hold no controls. */
.home-card__cover { pointer-events: none; }

.home-card__cover {
  position: relative;
  aspect-ratio: 16 / 9;
  overflow: hidden;
  background: var(--app-muted);
}
.home-card__art { width: 100%; height: 100%; }
.home-card__art :deep(svg) { display: block; width: 100%; height: 100%; }

.home-card__body {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  padding: 0.75rem 0.875rem 0.875rem;
}
.home-card__title {
  font-size: 0.875rem;
  font-weight: 600;
  line-height: 1.35;
  color: var(--app-foreground);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
@media (hover: hover) {
  .home-card:hover .home-card__title { color: var(--app-primary-ink); }
}
.home-card__meta {
  font-size: 0.75rem;
  color: var(--app-muted-foreground);
  font-variant-numeric: tabular-nums;
}
.home-card__enrolled {
  font-size: 0.6875rem;
  color: var(--app-muted-foreground);
}
.course-card-link::after {
  content: '';
  position: absolute;
  inset: 0;
}
.course-card-link:focus-visible::after {
  outline: 2px solid var(--app-primary);
  outline-offset: -2px;
}
</style>
