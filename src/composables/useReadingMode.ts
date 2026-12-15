import { computed, onScopeDispose, readonly, ref, watch, type Ref } from 'vue'

/** Downward scroll, in px, before the player's bars leave a text lesson. */
export const READING_HIDE_THRESHOLD = 24

export interface ReadingChromeInput {
  /** Whether the header and footer are shown now. */
  shown: boolean
  lessonType: string | null | undefined
  /** The phone layout: the width at which the tab bar shows. */
  phone: boolean
  /** A lesson has just opened. */
  entering: boolean
  /** A text field has focus, or the on-screen keyboard is open. */
  editing: boolean
  focusInBars: boolean
  /** The lesson is scrolled to its end. */
  atEnd: boolean
  /** The latest scroll and how far it has travelled in that direction. */
  scroll?: { direction: 'up' | 'down', distance: number }
  /** A tap in the reading area, not on a link, control or text selection. */
  tapped?: boolean
}

/** Whether the lesson player's header and footer are shown. */
export function readingChromeShown(input: ReadingChromeInput): boolean {
  // Static chrome everywhere but a text lesson on a phone.
  if (!input.phone || input.lessonType !== 'text') return true
  if (input.entering || input.editing || input.focusInBars || input.atEnd || input.tapped) return true
  if (input.scroll?.direction === 'up') return true
  if (input.scroll?.direction === 'down' && input.scroll.distance > READING_HIDE_THRESHOLD) return false
  return input.shown
}

const CONTROLS = 'a, button, input, textarea, select, label, summary, video, audio, iframe, [role="button"], [role="link"], [tabindex], [contenteditable]'
const TEXT_INPUT_TYPES = new Set(['', 'text', 'search', 'email', 'url', 'tel', 'password', 'number', 'date', 'datetime-local', 'month', 'time', 'week'])

/** Whether `el` takes typed text, so the keyboard may be up for it. */
export function isTextField(el: Element | null): boolean {
  if (!el) return false
  if (el instanceof HTMLTextAreaElement) return !el.readOnly && !el.disabled
  if (el instanceof HTMLInputElement) return TEXT_INPUT_TYPES.has(el.type) && !el.readOnly && !el.disabled
  return el instanceof HTMLElement && el.isContentEditable
}

export interface ReadingModeOptions {
  /** The lesson's own scroller. A new element per lesson is fine. */
  scroller: Ref<HTMLElement | null>
  /** The bars that reading mode hides. */
  header: Ref<HTMLElement | null>
  footer: Ref<HTMLElement | null>
  lessonType: Ref<string | null | undefined>
  phone: Ref<boolean>
  /** Changes on entry to every lesson. */
  lessonKey: Ref<string | null | undefined>
  /** When false, keep mobile reading bars static instead of hiding on scroll. */
  autoHide?: Ref<boolean>
  onPositionChange: () => void
}

/**
 * Reading mode for the lesson player: whether its header and footer are
 * shown, from one animation-frame-throttled listener on the lesson's
 * scroller plus taps, focus and lesson entry (`readingChromeShown`).
 * `active` is false wherever chrome stays static.
 */
export function useReadingMode({ scroller, header, footer, lessonType, phone, lessonKey, autoHide, onPositionChange }: ReadingModeOptions) {
  const shown = ref(true)
  // The bars' heights, so the lesson can pad its own ends while they overlay it.
  const insets = ref({ top: 0, bottom: 0 })
  const bars = [header, footer]
  const active = computed(() => phone.value && lessonType.value === 'text' && (autoHide?.value ?? true))
  let lastTop = 0
  let direction: 'up' | 'down' | null = null
  let travel = 0
  let frame = 0

  const inBars = (target: EventTarget | null) => target instanceof Node && bars.some(bar => bar.value?.contains(target))
  const editing = () => isTextField(document.activeElement) || document.documentElement.classList.contains('keyboard-open')
  const atEnd = (el: HTMLElement) => el.scrollTop + el.clientHeight >= el.scrollHeight - 2

  function update(event: Partial<ReadingChromeInput>) {
    shown.value = readingChromeShown({
      shown: shown.value, lessonType: lessonType.value, phone: phone.value,
      entering: false, editing: editing(), focusInBars: false, atEnd: false, ...event,
    })
  }

  function onFrame() {
    frame = 0
    const el = scroller.value
    if (!el) return
    const top = el.scrollTop
    const delta = top - lastTop
    lastTop = top
    if (delta === 0) return
    const next = delta > 0 ? 'down' : 'up'
    if (next !== direction) travel = 0
    direction = next
    travel += Math.abs(delta)
    update({ scroll: { direction: next, distance: travel }, atEnd: atEnd(el) })
  }
  function onScroll() {
    onPositionChange()
    if (!frame) frame = requestAnimationFrame(onFrame)
  }
  /**
   * Bars brought back by anything but a scroll need a fresh scroll down to
   * leave: scrolling up to now (a tap can land mid-fling) counts for nothing.
   */
  function revealBy(event: Partial<ReadingChromeInput>) {
    if (frame) cancelAnimationFrame(frame)
    frame = 0
    lastTop = scroller.value?.scrollTop ?? 0
    direction = null
    travel = 0
    update(event)
  }
  function onClick(event: MouseEvent) {
    const target = event.target
    if (target instanceof Element && target.closest(CONTROLS)) return
    if (window.getSelection()?.isCollapsed === false) return
    revealBy({ tapped: true })
  }
  function onFocusIn(event: FocusEvent) {
    if (inBars(event.target)) revealBy({ focusInBars: true })
    else if (isTextField(event.target as Element | null)) revealBy({})
  }

  watch(scroller, (el, previous) => {
    previous?.removeEventListener('scroll', onScroll)
    previous?.removeEventListener('click', onClick)
    el?.addEventListener('scroll', onScroll, { passive: true })
    el?.addEventListener('click', onClick)
    lastTop = el?.scrollTop ?? 0
  }, { immediate: true, flush: 'post' })
  watch(lessonKey, () => revealBy({ entering: true }))
  watch(active, (on) => { if (!on) shown.value = true })
  const measure = () => {
    insets.value = { top: header.value?.offsetHeight ?? 0, bottom: footer.value?.offsetHeight ?? 0 }
  }
  const resize = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measure)
  watch(bars, (elements) => {
    resize?.disconnect()
    for (const el of elements) if (el) resize?.observe(el)
    measure()
  }, { immediate: true, flush: 'post' })
  document.addEventListener('focusin', onFocusIn)
  onScopeDispose(() => {
    resize?.disconnect()
    document.removeEventListener('focusin', onFocusIn)
    scroller.value?.removeEventListener('scroll', onScroll)
    scroller.value?.removeEventListener('click', onClick)
    if (frame) cancelAnimationFrame(frame)
  })

  return {
    active,
    shown: readonly(shown),
    insets: readonly(insets),
    /** Show the bars (the progress rail's action). */
    reveal: () => revealBy({ tapped: true }),
  }
}
