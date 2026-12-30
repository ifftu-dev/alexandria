<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { RouterLink } from 'vue-router'
import { useI18n } from 'vue-i18n'
import type { Course, CourseTimingProgress } from '@/types'
import { isInSystemEdgeZone } from '@/composables/useTouchGestures'
import { fallbackCourseCover } from '@/utils/courseCover'
import { sanitizeSvg } from '@/utils/sanitize'

type Slide = {
  course: Course
  progress: CourseTimingProgress | null
  activityAt: string | null
}

const props = withDefaults(defineProps<{
  slides: readonly Slide[]
  showProgress: boolean
  /** Courses shown at once: 1 is the carousel, more stacks compact rows paged in fixed groups. */
  pageSize?: number
}>(), { pageSize: 1 })

const { t, locale } = useI18n()
// The course the learner is on. Paging a group selects its first course, so
// a group shrinking back to one course keeps showing where they were.
const selected = ref<string | null>(null)
const size = computed(() => Math.max(1, Math.floor(props.pageSize)))
const index = computed(() => Math.max(0, props.slides.findIndex(item => item.course.id === selected.value)))
const start = computed(() => Math.floor(index.value / size.value) * size.value)
const visible = computed(() => props.slides.slice(start.value, start.value + size.value))
const stacked = computed(() => size.value > 1)
const hasPrevious = computed(() => start.value > 0)
const hasNext = computed(() => start.value + size.value < props.slides.length)

const count = computed(() => {
  const format = new Intl.NumberFormat(locale.value)
  const first = format.format(start.value + 1)
  const last = start.value + visible.value.length
  const current = visible.value.length > 1 ? `${first}–${format.format(last)}` : first
  return t('dashboard.home.hero.position', { current, total: format.format(props.slides.length) })
})
const announcement = computed(() => `${count.value} · ${visible.value.map(item => item.course.title).join(', ')}`)

const cover = (slide: Slide) => sanitizeSvg(slide.course.thumbnail_svg || fallbackCourseCover(slide.course))
const percentLabel = (percent: number) => new Intl.NumberFormat(locale.value, { style: 'percent' }).format(percent / 100)
const titleId = (slide: Slide) => `home-resume-title-${slide.course.id}`

function lastActivity(slide: Slide) {
  const at = Date.parse(slide.activityAt ?? '')
  if (!Number.isFinite(at)) return null
  const minutes = Math.max(0, Math.floor((Date.now() - at) / 60_000))
  const format = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })
  if (minutes < 60) return format.format(-minutes, 'minute')
  if (minutes < 1440) return format.format(-Math.floor(minutes / 60), 'hour')
  return format.format(-Math.floor(minutes / 1440), 'day')
}

const root = ref<HTMLElement | null>(null)
const previousButton = ref<HTMLButtonElement | null>(null)
const nextButton = ref<HTMLButtonElement | null>(null)

function step(offset: number) {
  const next = props.slides[start.value + offset * size.value]
  if (!next) return
  const hadFocus = !!root.value?.contains(document.activeElement)
  selected.value = next.course.id
  // An arrow that disables itself drops focus; hand it to the other arrow so
  // keyboard paging carries on.
  if (hadFocus) {
    void nextTick(() => {
      const active = document.activeElement
      if (root.value?.contains(active) && !(active instanceof HTMLButtonElement && active.disabled)) return
      ;(hasNext.value ? nextButton.value : previousButton.value)?.focus()
    })
  }
}

function horizontalDirection(target: EventTarget | null) {
  return target instanceof Element && getComputedStyle(target).direction === 'rtl' ? -1 : 1
}

function handleKey(event: KeyboardEvent) {
  if (props.slides.length <= size.value || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
  if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
  event.preventDefault()
  step((event.key === 'ArrowRight' ? 1 : -1) * horizontalDirection(event.currentTarget))
}

let touch: { x: number; y: number; id: number } | null = null
function startSwipe(event: TouchEvent) {
  touch = null
  if (props.slides.length <= size.value || event.touches.length !== 1 || (event.target instanceof Element && event.target.closest('a, button'))) return
  const point = event.touches[0]!
  if (!isInSystemEdgeZone(point.clientX, point.clientY, window.innerWidth, window.innerHeight)) {
    touch = { x: point.clientX, y: point.clientY, id: point.identifier }
  }
}
function endSwipe(event: TouchEvent) {
  const begin = touch
  touch = null
  const end = event.changedTouches[0]
  if (!begin || !end || end.identifier !== begin.id || event.touches.length) return
  const dx = end.clientX - begin.x
  const dy = end.clientY - begin.y
  if (Math.abs(dx) >= 48 && Math.abs(dx) > 1.5 * Math.abs(dy)) {
    step((dx < 0 ? 1 : -1) * horizontalDirection(event.currentTarget))
  }
}
</script>

<template>
  <div ref="root" class="continue-learning" @keydown="handleKey">
    <div class="flex flex-wrap items-center justify-between gap-x-2">
      <h2 id="home-continue-heading" class="text-base font-semibold">{{ t('plugins.widgets.items.continue_learning.title') }}</h2>
      <div v-if="visible.length" class="flex items-center text-xs tabular-nums text-muted-foreground">
        <span class="me-1" dir="ltr" data-testid="home-carousel-position">{{ count }}</span>
        <template v-if="slides.length > size">
          <button ref="previousButton" type="button" class="slide-arrow pressable" :disabled="!hasPrevious" :aria-label="t('dashboard.home.hero.previousSlide')" @click="step(-1)">
            <svg class="size-4 rtl:-scale-x-100" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m15 5-7 7 7 7" /></svg>
          </button>
          <button ref="nextButton" type="button" class="slide-arrow pressable" :disabled="!hasNext" :aria-label="t('dashboard.home.hero.nextSlide')" @click="step(1)">
            <svg class="size-4 rtl:-scale-x-100" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 5 7 7-7 7" /></svg>
          </button>
        </template>
      </div>
    </div>
    <template v-if="visible.length">
      <p v-if="slides.length > size" class="sr-only" aria-live="polite">{{ announcement }}</p>
      <div
        class="resume-list"
        :class="{ 'resume-list--stacked': stacked }"
        @touchstart.passive="startSwipe"
        @touchend.passive="endSwipe"
        @touchcancel="touch = null"
      >
        <article
          v-for="slide in visible"
          :key="slide.course.id"
          class="resume-card"
          :class="{ 'resume-card--row': stacked }"
          data-testid="home-resume"
        >
          <div class="resume-cover" aria-hidden="true" v-html="cover(slide)" />
          <div class="resume-body min-w-0">
            <h3 :id="titleId(slide)" class="font-semibold leading-snug">{{ slide.course.title }}</h3>
            <p v-if="slide.progress?.next_element_title" class="mt-1 text-xs text-muted-foreground" data-testid="home-resume-meta">
              {{ t('dashboard.home.hero.resumeLesson', { title: slide.progress.next_element_title }) }}
            </p>
          </div>
          <div v-if="showProgress && slide.progress && slide.progress.percent !== null" class="resume-progress">
            <div
              class="resume-track"
              role="progressbar"
              :aria-label="t('courses.progress.percent', { percent: slide.progress.percent })"
              :aria-valuenow="slide.progress.percent"
              data-testid="cover-progress"
            >
              <div class="resume-fill" :style="{ width: `${slide.progress.percent}%` }" />
            </div>
            <span>{{ percentLabel(slide.progress.percent) }}</span>
          </div>
          <div class="resume-footer">
            <span v-if="lastActivity(slide)" class="resume-active">{{ t('dashboard.home.hero.lastActivity', { when: lastActivity(slide) }) }}</span>
            <RouterLink :to="`/learn/${slide.course.id}`" class="resume-link pressable" :aria-describedby="titleId(slide)">
              {{ t('dashboard.home.hero.resumeCta') }}
            </RouterLink>
          </div>
        </article>
        <template v-if="stacked">
          <div v-for="slot in size - visible.length" :key="`slot-${slot}`" class="resume-slot" aria-hidden="true" />
        </template>
      </div>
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
@media (hover: hover) {
  .slide-arrow:hover:not(:disabled) { box-shadow: inset 0 0 0 1.5px currentColor; }
}
.resume-list { display: flex; flex-direction: column; margin-block: auto; }
.resume-card {
  display: grid;
  grid-template-columns: clamp(5rem, 30%, 8.5rem) minmax(0, 1fr);
  align-items: center;
  gap: 0.6rem 0.75rem;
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
@media (hover: hover) {
  .resume-link:hover { text-decoration: underline; text-underline-offset: 0.2em; }
}

/* Stacked beside expanded metrics: compact rows split by a hairline in the
   panel's own text colour, each with its own Resume. */
.resume-list--stacked { flex: 1; margin-block: 0; }
/* Rows share the panel's height in equal slots, and empty slots keep one or
   two courses at the size they would have among three. */
.resume-card--row, .resume-slot { flex: 1 1 0; }
/* The outer tracks pad each row (0.55rem + the 0.15rem gap) as content, so
   empty slots grow by the same share as a row. */
.resume-card--row {
  align-content: center;
  grid-template-columns: clamp(4rem, 22%, 5.5rem) minmax(0, 1fr) auto;
  grid-template-rows: 0.55rem auto auto auto 0.55rem;
  grid-template-areas:
    ". . ."
    "cover body action"
    "cover progress action"
    "cover active action"
    ". . .";
  align-items: center;
  gap: 0.15rem 0.75rem;
}
.resume-card--row + .resume-card--row {
  border-top: 1px solid color-mix(in srgb, currentColor 24%, transparent);
}
.resume-card--row .resume-cover { grid-area: cover; align-self: center; }
.resume-card--row .resume-body { grid-area: body; }
.resume-card--row .resume-body h3 { font-size: 0.875rem; }
.resume-card--row .resume-body p { margin-top: 0.1rem; }
.resume-card--row .resume-progress { grid-area: progress; padding-top: 0.2rem; }
.resume-card--row .resume-footer { display: contents; }
.resume-card--row .resume-active { grid-area: active; font-size: 0.75rem; color: var(--app-muted-foreground); }
.resume-card--row .resume-link { grid-area: action; margin-inline-start: 0; }
</style>
