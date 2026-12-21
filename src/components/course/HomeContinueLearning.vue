<script setup lang="ts">
import { computed, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { useI18n } from 'vue-i18n'
import type { Course, CourseTimingProgress } from '@/types'
import { isInSystemEdgeZone } from '@/composables/useTouchGestures'
import { fallbackCourseCover } from '@/utils/courseCover'
import { sanitizeSvg } from '@/utils/sanitize'

const props = defineProps<{
  slides: readonly {
    course: Course
    progress: CourseTimingProgress | null
    activityAt: string | null
  }[]
  showProgress: boolean
}>()

const { t, locale } = useI18n()
const selected = ref<string | null>(null)
const index = computed(() => Math.max(0, props.slides.findIndex(item => item.course.id === selected.value)))
const slide = computed(() => props.slides[index.value])
const cover = computed(() => slide.value
  ? sanitizeSvg(slide.value.course.thumbnail_svg || fallbackCourseCover(slide.value.course))
  : '')
const percent = computed(() => slide.value?.progress?.percent ?? null)
const count = computed(() => {
  const format = new Intl.NumberFormat(locale.value)
  return t('dashboard.home.hero.position', { current: format.format(index.value + 1), total: format.format(props.slides.length) })
})
const lastActivity = computed(() => {
  const at = Date.parse(slide.value?.activityAt ?? '')
  if (!Number.isFinite(at)) return null
  const minutes = Math.max(0, Math.floor((Date.now() - at) / 60_000))
  const format = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })
  if (minutes < 60) return format.format(-minutes, 'minute')
  if (minutes < 1440) return format.format(-Math.floor(minutes / 60), 'hour')
  return format.format(-Math.floor(minutes / 1440), 'day')
})

function step(offset: number) {
  const next = props.slides[index.value + offset]
  if (next) selected.value = next.course.id
}

function horizontalDirection(target: EventTarget | null) {
  return target instanceof Element && getComputedStyle(target).direction === 'rtl' ? -1 : 1
}

function handleKey(event: KeyboardEvent) {
  if (props.slides.length < 2 || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
  if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
  event.preventDefault()
  step((event.key === 'ArrowRight' ? 1 : -1) * horizontalDirection(event.currentTarget))
}

let touch: { x: number; y: number; id: number } | null = null
function startSwipe(event: TouchEvent) {
  touch = null
  if (props.slides.length < 2 || event.touches.length !== 1 || (event.target instanceof Element && event.target.closest('a, button'))) return
  const point = event.touches[0]!
  if (!isInSystemEdgeZone(point.clientX, point.clientY, window.innerWidth, window.innerHeight)) {
    touch = { x: point.clientX, y: point.clientY, id: point.identifier }
  }
}
function endSwipe(event: TouchEvent) {
  const start = touch
  touch = null
  const end = event.changedTouches[0]
  if (!start || !end || end.identifier !== start.id || event.touches.length) return
  const dx = end.clientX - start.x
  const dy = end.clientY - start.y
  if (Math.abs(dx) >= 48 && Math.abs(dx) > 1.5 * Math.abs(dy)) {
    step((dx < 0 ? 1 : -1) * horizontalDirection(event.currentTarget))
  }
}
</script>

<template>
  <div class="continue-learning" @keydown="handleKey">
    <div class="flex flex-wrap items-center justify-between gap-x-2">
      <h2 id="home-continue-heading" class="text-base font-semibold">{{ t('plugins.widgets.items.continue_learning.title') }}</h2>
      <div v-if="slide" class="flex items-center text-xs tabular-nums text-muted-foreground">
        <span class="me-1" data-testid="home-carousel-position">{{ count }}</span>
        <template v-if="slides.length > 1">
          <button type="button" class="slide-arrow pressable" :disabled="index === 0" :aria-label="t('dashboard.home.hero.previousSlide')" @click="step(-1)">
            <svg class="size-4 rtl:-scale-x-100" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m15 5-7 7 7 7" /></svg>
          </button>
          <button type="button" class="slide-arrow pressable" :disabled="index === slides.length - 1" :aria-label="t('dashboard.home.hero.nextSlide')" @click="step(1)">
            <svg class="size-4 rtl:-scale-x-100" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 5 7 7-7 7" /></svg>
          </button>
        </template>
      </div>
    </div>
    <template v-if="slide">
      <p v-if="slides.length > 1" class="sr-only" aria-live="polite">{{ count }} · {{ slide.course.title }}</p>
      <article
        class="resume-card"
        data-testid="home-resume"
        @touchstart.passive="startSwipe"
        @touchend.passive="endSwipe"
        @touchcancel="touch = null"
      >
        <div class="resume-cover" aria-hidden="true" v-html="cover" />
        <div class="min-w-0">
          <h3 class="font-semibold leading-snug">{{ slide.course.title }}</h3>
          <p v-if="slide.progress?.next_element_title" class="mt-1 text-xs text-muted-foreground" data-testid="home-resume-meta">
            {{ t('dashboard.home.hero.resumeLesson', { title: slide.progress.next_element_title }) }}
          </p>
        </div>
        <div v-if="showProgress && percent !== null" class="resume-progress">
          <div
            class="resume-track"
            role="progressbar"
            :aria-label="t('courses.progress.percent', { percent })"
            :aria-valuenow="percent"
            data-testid="cover-progress"
          >
            <div class="resume-fill" :style="{ width: `${percent}%` }" />
          </div>
          <span>{{ new Intl.NumberFormat(locale, { style: 'percent' }).format(percent / 100) }}</span>
        </div>
        <div class="resume-footer">
          <span v-if="lastActivity">{{ t('dashboard.home.hero.lastActivity', { when: lastActivity }) }}</span>
          <RouterLink :to="`/learn/${slide.course.id}`" class="resume-link pressable">
            {{ t('dashboard.home.hero.resumeCta') }}
          </RouterLink>
        </div>
      </article>
    </template>
    <slot v-else />
  </div>
</template>

<style scoped>
.continue-learning { display: flex; flex: 1; flex-direction: column; gap: 0.55rem; }
.slide-arrow {
  display: grid;
  place-items: center;
  width: 2.75rem;
  height: 2.75rem;
  border-radius: 0.5rem;
}
.slide-arrow { background: var(--app-muted); }
.slide-arrow:disabled { opacity: 0.4; }
.slide-arrow:hover:not(:disabled) { box-shadow: inset 0 0 0 1.5px currentColor; }
.resume-card {
  display: grid;
  grid-template-columns: clamp(5rem, 30%, 8.5rem) minmax(0, 1fr);
  align-items: center;
  gap: 0.6rem 0.75rem;
  margin-block: auto;
}
.resume-cover {
  aspect-ratio: 16 / 9;
  overflow: hidden;
  border-radius: 0.6rem;
  background: var(--app-muted);
}
.resume-cover :deep(svg) { display: block; width: 100%; height: 100%; }
.resume-progress, .resume-footer {
  grid-column: 1 / -1;
  display: flex;
  align-items: center;
  gap: 0.55rem;
  font-size: 0.75rem;
  color: var(--app-muted-foreground);
}
.resume-footer { flex-wrap: wrap; }
.resume-progress { font-variant-numeric: tabular-nums; }
.resume-track { flex: 1; height: 0.3rem; border-radius: 1rem; overflow: hidden; background: var(--app-muted); }
.resume-fill { height: 100%; background: var(--app-primary-ink); }
.resume-link {
  margin-inline-start: auto;
  padding: 0.5rem 0.7rem;
  min-height: 2.75rem;
  display: inline-flex;
  align-items: center;
  border-radius: 0.55rem;
  white-space: nowrap;
  /* Inverted: the panel's text colour as the fill, its surface as the label. */
  background: var(--app-card-foreground);
  color: var(--app-card);
  font-weight: 650;
}
.resume-link:hover { text-decoration: underline; text-underline-offset: 0.2em; }
</style>
