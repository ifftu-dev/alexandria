<script setup lang="ts">
// What sits on a course or tutorial cover, over the art: the kind pill (top
// start), the length pill (bottom end) and, once the learner has started, a
// thin progress bar along the bottom edge. Place it inside the cover's
// positioned box. The art itself is never touched.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CourseTiming } from '@/types'
import { formatLength, startedProgress, type LengthKind } from '@/utils/courseLength'
import { useCoverProgressColor } from '@/composables/useDisplayChoices'

const props = withDefaults(defineProps<{
  kind: LengthKind
  timing: CourseTiming | null
  /** Show the Course/Tutorial pill. Off where the page already says which. */
  kindPill?: boolean
  /** Show the length pill. */
  lengthPill?: boolean
  /** Show the progress bar once started (Home's widget option can turn it off). */
  progressBar?: boolean
  /** Smaller pills, for small covers (the resume banner, list rows). */
  small?: boolean
}>(), { kindPill: true, lengthPill: true, progressBar: true, small: false })

const { t } = useI18n()
const progressColor = useCoverProgressColor()

const length = computed(() => {
  if (!props.lengthPill) return null
  const seconds = props.timing?.total_seconds ?? 0
  return seconds > 0 ? formatLength(seconds, props.kind, t) : null
})
const progress = computed(() => (props.progressBar ? startedProgress(props.timing) : null))
</script>

<template>
  <div class="cover-overlays" :class="{ 'cover-overlays--small': small }">
    <span v-if="kindPill" class="cover-pill cover-pill--kind" :class="kind === 'tutorial' ? 'cover-pill--tutorial' : 'cover-pill--course'">
      <svg v-if="kind === 'tutorial'" class="cover-pill__icon" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M8 5v14l11-7z" /></svg>
      <svg v-else class="cover-pill__icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
        <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253" />
      </svg>
      {{ kind === 'tutorial' ? t('courses.card.tutorial') : t('courses.card.course') }}
    </span>
    <span
      v-if="length"
      class="cover-pill cover-pill--length"
      data-testid="cover-length"
      :aria-label="t('courses.length.label', { length })"
      :title="timing?.estimated ? t('courses.length.estimated') : undefined"
    >
      <svg class="cover-pill__icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.25" aria-hidden="true">
        <circle cx="12" cy="12" r="8.5" />
        <path stroke-linecap="round" d="M12 7.5V12l3 2" />
      </svg>
      {{ length }}
    </span>
    <div
      v-if="progress"
      class="cover-bar"
      :class="{ 'cover-bar--accent': progressColor === 'accent' }"
      role="progressbar"
      data-testid="cover-progress"
      :aria-valuenow="progress.percent ?? 0"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-label="t('courses.progress.bar', { percent: progress.percent ?? 0 })"
    >
      <span class="cover-bar__fill" :style="{ width: `${progress.percent ?? 0}%` }" />
    </div>
  </div>
</template>

<style scoped>
.cover-overlays {
  position: absolute;
  inset: 0;
  pointer-events: none;
}

.cover-pill {
  position: absolute;
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.1875rem 0.4375rem;
  font-size: 0.6875rem;
  font-weight: 600;
  line-height: 1.2;
  letter-spacing: 0.01em;
  color: #fff;
  background: rgb(0 0 0 / 0.6);
  border-radius: 0.375rem;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.cover-pill__icon {
  width: 0.75rem;
  height: 0.75rem;
  flex-shrink: 0;
}
.cover-pill--kind {
  top: 0.5rem;
  inset-inline-start: 0.5rem;
  border-radius: 999px;
}
.cover-pill--course { background: color-mix(in srgb, var(--app-success) 80%, black); }
.cover-pill--tutorial { background: color-mix(in srgb, var(--app-primary) 85%, black); }
.cover-pill--length {
  bottom: 0.625rem;
  inset-inline-end: 0.5rem;
}

.cover-overlays--small .cover-pill {
  font-size: 0.625rem;
  padding: 0.125rem 0.3125rem;
}
.cover-overlays--small .cover-pill--length {
  bottom: 0.5rem;
  inset-inline-end: 0.3125rem;
}

.cover-bar {
  position: absolute;
  inset-inline: 0;
  bottom: 0;
  height: 4px;
  background: var(--app-cover-track);
}
.cover-bar__fill {
  display: block;
  height: 100%;
  background: var(--app-cover-gold);
  border-start-end-radius: 2px;
  border-end-end-radius: 2px;
}
.cover-bar--accent .cover-bar__fill { background: var(--app-primary); }
</style>
