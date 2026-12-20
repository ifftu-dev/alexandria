<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import type { CallPanel } from '@/utils/callKinds'

const props = defineProps<{
  panels: CallPanel[]
  /** No panel until one is opened, at every width (a guest's call: nothing to peek at). */
  startClosed?: boolean
}>()
const emit = defineEmits<{ panelChange: [panel: CallPanel | null] }>()
const windowWidth = ref(window.innerWidth)
const layoutHeight = ref(document.documentElement.clientHeight)
function onResize() {
  windowWidth.value = window.innerWidth
  layoutHeight.value = document.documentElement.clientHeight
}
window.addEventListener('resize', onResize)
onUnmounted(() => window.removeEventListener('resize', onResize))
const phone = computed(() => windowWidth.value < 1024)
const wide = computed(() => windowWidth.value >= 1280)
const selected = ref<CallPanel>(props.panels[0]!)
const expanded = ref(false)
const sheet = computed(() => phone.value && windowWidth.value <= layoutHeight.value)
const rests = ['peek', 'half', 'full'] as const
const rest = ref<typeof rests[number]>('peek')
const peeking = computed(() => sheet.value && rest.value === 'peek')
const visible = computed(() => expanded.value || (!props.startClosed && (wide.value || phone.value)))
watch([wide, phone], () => {
  expanded.value = false
  rest.value = 'peek'
})
function changeRest(direction: number) {
  const index = Math.max(0, Math.min(rests.length - 1, rests.indexOf(rest.value) + direction))
  rest.value = rests[index]!
  if (props.startClosed && rest.value === 'peek') dismiss()
}
function dismiss() {
  expanded.value = false
  rest.value = 'peek'
}
let touchY = 0
let dragged = false
function startSheetDrag(event: PointerEvent) {
  touchY = event.clientY
  dragged = false
  const handle = event.currentTarget as HTMLElement
  handle.setPointerCapture(event.pointerId)
}
function finishSheetDrag(event: PointerEvent) {
  const distance = touchY - event.clientY
  if (Math.abs(distance) < 24) return
  dragged = true
  changeRest(Math.sign(distance))
}
function stepSheet(event: MouseEvent) {
  if (dragged && event.detail) return
  if (rest.value === 'full') changeRest(-2)
  else changeRest(1)
}
watch(() => props.panels, panels => {
  if (!panels.includes(selected.value)) selected.value = panels[0]!
})
watch(() => visible.value && !peeking.value ? selected.value : null, panel => emit('panelChange', panel), { immediate: true })
onUnmounted(() => emit('panelChange', null))

function openPanel(panel: CallPanel) {
  selected.value = panel
  expanded.value = true
  if (rest.value === 'peek') rest.value = 'half'
}

const tabs = ref<HTMLElement>()
function moveTab(event: KeyboardEvent, index: number) {
  const rtl = getComputedStyle(tabs.value!).direction === 'rtl'
  let next = index
  switch (event.key) {
    case 'ArrowLeft': next += rtl ? 1 : -1; break
    case 'ArrowRight': next += rtl ? -1 : 1; break
    case 'Home': next = 0; break
    case 'End': next = props.panels.length - 1; break
    default: return
  }
  event.preventDefault()
  next = (next + props.panels.length) % props.panels.length
  selected.value = props.panels[next]!
  void nextTick(() => tabs.value?.querySelectorAll<HTMLButtonElement>('[role=tab]')[next]?.focus())
}

const width = ref(400)
const clampWidth = (value: number) => Math.max(360, Math.min(480, value))
let dragStart = 0
let initialWidth = 0
function startResize(event: PointerEvent) {
  const handle = event.currentTarget as HTMLElement
  handle.setPointerCapture(event.pointerId)
  dragStart = event.clientX
  initialWidth = width.value
}
function resize(event: PointerEvent) {
  const handle = event.currentTarget as HTMLElement
  if (!handle.hasPointerCapture(event.pointerId)) return
  const direction = getComputedStyle(handle).direction === 'rtl' ? 1 : -1
  width.value = clampWidth(initialWidth + direction * (event.clientX - dragStart))
}
function resizeByKey(event: KeyboardEvent) {
  if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return
  event.preventDefault()
  const rtl = getComputedStyle(event.currentTarget as Element).direction === 'rtl'
  width.value = clampWidth(width.value + ((event.key === 'ArrowLeft') !== rtl ? 10 : -10))
}
</script>

<template>
  <div class="call-shell flex min-h-0 flex-1 flex-col overflow-hidden">
    <slot name="status" :open-panel="openPanel" :phone="phone" />
    <div class="call-workspace" :data-rest="sheet && visible ? rest : undefined" :data-panel="visible || undefined">
      <section class="stage-region flex min-h-0 min-w-0 flex-col" data-testid="call-column">
        <slot name="stage" :phone="phone" />
      </section>
      <div class="bar-region min-w-0"><slot name="controls" :open-panel="openPanel" :phone="phone" /></div>
      <section v-if="visible" role="region" :aria-label="$t('interviews.shell.panels')" data-testid="call-column"
        class="call-panel relative flex min-w-0 min-h-0 shrink-0 flex-col border-border bg-card lg:border-s"
        :class="{ drawer: !wide && !phone && selected !== 'chat' }" :style="{ '--panel-width': width + 'px' }"
        @keydown.esc="dismiss">
        <div v-if="wide" class="resize-handle" role="separator" tabindex="0" aria-orientation="vertical"
          :aria-label="$t('interviews.shell.resize')" :aria-valuenow="width" :aria-valuemin="360" :aria-valuemax="480"
          @pointerdown.prevent="startResize" @pointermove="resize" @keydown="resizeByKey" />
        <div v-if="sheet" class="sheet-heading flex shrink-0 items-center justify-center gap-1 border-b border-border px-2">
          <slot v-if="peeking" name="peek" :open-panel="openPanel" />
          <button class="grid size-11 shrink-0 touch-none place-items-center rounded-lg hover:bg-muted"
            :aria-label="$t('interviews.shell.resize')" :aria-expanded="!peeking"
            @click="stepSheet" @pointerdown="startSheetDrag" @pointerup="finishSheetDrag"
            @keydown.up.prevent="changeRest(1)" @keydown.down.prevent="changeRest(-1)"
            @keydown.home.prevent="rest = 'peek'" @keydown.end.prevent="rest = 'full'">
            <span aria-hidden="true" class="h-1 w-7 rounded-full bg-muted-foreground" />
          </button>
        </div>
        <div v-if="!peeking" class="flex shrink-0 items-center border-b border-border">
          <div ref="tabs" class="flex min-w-0 flex-1 overflow-x-auto" role="tablist" :aria-label="$t('interviews.shell.panels')">
            <button v-for="(panel, index) in panels" :id="'call-tab-' + panel" :key="panel" role="tab"
              class="min-h-11 min-w-11 shrink-0 px-2 text-xs font-medium" :class="selected === panel ? 'border-b-2 border-primary text-primary-text' : 'text-muted-foreground'"
              :tabindex="selected === panel ? 0 : -1" :aria-selected="selected === panel" aria-controls="call-panel-content"
              @click="selected = panel" @keydown="moveTab($event, index)">{{ $t('interviews.shell.panel.' + panel) }}</button>
          </div>
          <button v-if="startClosed || (!wide && !phone)" class="h-11 w-11 shrink-0" :aria-label="$t('interviews.common.close')" @click="dismiss">×</button>
        </div>
        <div v-if="!peeking" id="call-panel-content" role="tabpanel" :aria-labelledby="'call-tab-' + selected" class="flex min-h-0 flex-1 flex-col overflow-y-auto">
          <slot :name="selected" />
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.call-workspace {
  display: grid;
  flex: 1;
  min-height: 0;
  grid-template-columns: minmax(0, 1fr) auto;
  grid-template-rows: minmax(0, 1fr) auto;
}
.stage-region { grid-area: 1 / 1; }
.bar-region { grid-area: 2 / 1; }
.call-panel { grid-area: 1 / 2 / 3; inline-size: var(--panel-width); }
.call-panel :deep(button), .call-panel :deep(select), .call-panel :deep(input) { min-block-size: 44px; }
.call-panel :deep(button) { min-inline-size: 44px; }
.drawer { grid-area: 1 / 1; justify-self: end; z-index: 1; box-shadow: var(--shadow-lg); }
:root[data-motion='full'] .drawer { animation: enter-drawer var(--transition-base); }
.drawer:dir(rtl) { --drawer-start: -100%; }
@keyframes enter-drawer { from { translate: var(--drawer-start, 100%) 0; } }

.resize-handle { position: absolute; inset-block: 0; inset-inline-start: -5px; width: 10px; cursor: col-resize; touch-action: none; z-index: 1; }
.resize-handle:focus-visible { outline: 2px solid var(--app-primary); }
@media (width < 1024px) and (orientation: portrait) {
  .call-workspace {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr) minmax(64px, 0fr) auto;
    transition: grid-template-rows var(--transition-base);
  }
  .call-workspace:not([data-panel]) { grid-template-rows: minmax(0, 1fr) 0 auto; }
  .call-workspace[data-rest='half'] { grid-template-rows: minmax(0, 1fr) minmax(64px, 1fr) auto; }
  :root.keyboard-open .call-workspace[data-panel],
  .call-workspace[data-rest='full'] { grid-template-rows: minmax(0, 0fr) minmax(64px, 1fr) auto; }
  .stage-region { overflow: hidden; }
  .bar-region { grid-row: 3; }
  .call-panel { grid-area: 2 / 1; inline-size: auto; border-block-start: 1px solid var(--app-border); overflow: hidden; }
  [data-rest='peek'] .sheet-heading { flex: 1; }
}
@media (width < 1024px) and (orientation: landscape) {
  .call-workspace[data-panel] { grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); }
  .call-panel { inline-size: auto; border-inline-start: 1px solid var(--app-border); }
}
</style>
