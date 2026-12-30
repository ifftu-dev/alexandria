<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useMotion } from '@/composables/useMotion'

interface Tab {
  key: string
  label: string
  count?: number
}

interface Props {
  tabs: Tab[]
  modelValue: string
  idPrefix?: string
  /** `underline` draws a page-level tab bar with pill counts. */
  variant?: 'segmented' | 'underline'
}

const props = withDefaults(defineProps<Props>(), { variant: 'segmented' })
const emit = defineEmits<{ 'update:modelValue': [key: string] }>()

const list = ref<HTMLElement | null>(null)
/** The tab in the tab order: the selected one, or the first if none is. */
const focusable = computed(() => props.tabs.some(tab => tab.key === props.modelValue) ? props.modelValue : props.tabs[0]?.key)

/**
 * WAI-ARIA tabs with automatic activation: the selected tab is the only one in
 * the tab order, and the arrow keys (mirrored right-to-left), Home and End
 * move focus and selection together, wrapping at the ends.
 */
function onKeydown(event: KeyboardEvent, index: number) {
  const count = props.tabs.length
  if (!count) return
  const rtl = (event.currentTarget as HTMLElement | null)?.closest('[dir]')?.getAttribute('dir') === 'rtl'
  const step = { ArrowRight: rtl ? -1 : 1, ArrowLeft: rtl ? 1 : -1 }[event.key]
  let next: number
  if (step !== undefined) next = (index + step + count) % count
  else if (event.key === 'Home') next = 0
  else if (event.key === 'End') next = count - 1
  else return
  event.preventDefault()
  const tab = props.tabs[next]
  if (!tab) return
  emit('update:modelValue', tab.key)
  void nextTick(() => list.value?.querySelectorAll<HTMLElement>('[role="tab"]')[next]?.focus())
}

/** The nearest box that scrolls sideways, starting at the tab row itself. */
function sidewaysScroller(from: HTMLElement): HTMLElement | null {
  for (let node: HTMLElement | null = from; node; node = node.parentElement) {
    const overflow = getComputedStyle(node).overflowX
    if ((overflow === 'auto' || overflow === 'scroll') && node.scrollWidth > node.clientWidth) return node
  }
  return null
}

const { reduced } = useMotion()
/**
 * On a narrow screen the tab row scrolls sideways; keep the selected tab in
 * view there. Only the row moves, never the page.
 */
function revealSelected(behavior: ScrollBehavior = reduced.value ? 'auto' : 'smooth') {
  const row = list.value
  const tab = row?.querySelector<HTMLElement>('[aria-selected="true"]')
  const scroller = row && tab ? sidewaysScroller(row) : null
  if (!scroller || !tab) return
  const box = scroller.getBoundingClientRect()
  const at = tab.getBoundingClientRect()
  // Clear of the edge fade (main.css, `data-more-*`).
  const margin = 48
  let shift = 0
  if (at.left < box.left + margin) shift = at.left - box.left - margin
  else if (at.right > box.right - margin) shift = at.right - box.right + margin
  if (shift) scroller.scrollBy({ left: shift, behavior })
}
watch([() => props.modelValue, () => props.tabs], () => { void nextTick(() => revealSelected()) })

/** Which edges hide more tabs, so the row can fade there. Physical sides: a right-to-left row scrolls from 0 down. */
const moreLeft = ref(false)
const moreRight = ref(false)
function measureEdges() {
  const row = list.value
  if (!row) return
  const hidden = row.scrollWidth - row.clientWidth
  const fromLeft = getComputedStyle(row).direction === 'rtl' ? hidden + row.scrollLeft : row.scrollLeft
  moreLeft.value = hidden > 1 && fromLeft > 1
  moreRight.value = hidden > 1 && fromLeft < hidden - 1
}
let resize: ResizeObserver | undefined
onMounted(() => {
  revealSelected('auto')
  measureEdges()
  if (typeof ResizeObserver === 'undefined' || !list.value) return
  // The row and its labels: a late font or a rotated phone changes what fits.
  resize = new ResizeObserver(() => { revealSelected('auto'); measureEdges() })
  resize.observe(list.value)
  for (const tab of list.value.children) resize.observe(tab)
})
onBeforeUnmount(() => resize?.disconnect())
</script>

<template>
  <div ref="list" class="tabs" :class="{ 'tabs--underline': variant === 'underline' }" :data-more-left="moreLeft || undefined" :data-more-right="moreRight || undefined" role="tablist" @scroll.passive="measureEdges">
    <button
      v-for="(tab, index) in tabs"
      :key="tab.key"
      type="button"
      role="tab"
      :id="idPrefix ? `${idPrefix}-tab-${tab.key}` : undefined"
      :aria-controls="idPrefix ? `${idPrefix}-panel-${tab.key}` : undefined"
      :data-tab="tab.key"
      class="tab pressable"
      :class="{ 'tab-active': modelValue === tab.key }"
      :aria-selected="modelValue === tab.key"
      :tabindex="focusable === tab.key ? 0 : -1"
      @click="emit('update:modelValue', tab.key)"
      @keydown="onKeydown($event, index)"
    >
      {{ tab.label }}
      <span
        v-if="tab.count !== undefined"
        class="tab-count"
      >{{ tab.count }}</span>
    </button>
  </div>
</template>
