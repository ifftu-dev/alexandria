<script setup lang="ts">
// "42% · 5h 40m left" under a course title, once the learner has started.
// Renders its slot instead when there is no started enrolment.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CourseTiming } from '@/types'
import { formatLength, startedProgress, type LengthKind } from '@/utils/courseLength'

const props = defineProps<{
  kind: LengthKind
  timing: CourseTiming | null
}>()

const { t } = useI18n()
const progress = computed(() => startedProgress(props.timing))
const left = computed(() => {
  const p = progress.value
  if (!p) return ''
  if (p.completed || p.remaining_seconds <= 0) return t('courses.progress.done')
  return t('courses.progress.left', { time: formatLength(p.remaining_seconds, props.kind, t) })
})
</script>

<template>
  <p v-if="progress" class="course-progress-line" data-testid="course-progress-line">
    <strong>{{ t('courses.progress.percent', { percent: progress.percent ?? 0 }) }}</strong>
    <span aria-hidden="true"> · </span>
    <span>{{ left }}</span>
  </p>
  <slot v-else />
</template>

<style scoped>
.course-progress-line {
  font-size: 0.75rem;
  line-height: 1.4;
  color: var(--app-muted-foreground);
  font-variant-numeric: tabular-nums;
}
.course-progress-line strong {
  font-weight: 600;
  color: var(--app-foreground);
}
</style>
