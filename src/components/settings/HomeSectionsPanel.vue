<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppBadge, AppButton } from '@/components/ui'
import { useAccountStatus } from '@/composables/useAccountStatus'
import {
  HOME_SECTIONS,
  type HomeSectionId,
  type useHomeSectionOrder,
} from '@/composables/useHomeSectionOrder'
import { useDashboardWidgetPreferences } from '@/composables/useWidgetConfig'
import { useNavigationDrag } from './useNavigationDrag'

const props = defineProps<{
  sectionOrder: ReturnType<typeof useHomeSectionOrder>
  active: boolean
}>()
const { t } = useI18n()
const { isInstructor, isParent } = useAccountStatus()
const { isWidgetEnabled } = useDashboardWidgetPreferences()

const sections = computed(() => props.sectionOrder.order.value.filter(id =>
  (id !== 'review_inbox' || isInstructor.value) && (id !== 'family_planner' || isParent.value),
))
const busy = ref(false)
const failed = ref(false)
const announcement = ref('')
const unavailable = computed(() => busy.value || !props.sectionOrder.ready.value)

async function write(action: () => Promise<void>, success: string) {
  if (unavailable.value) return
  busy.value = true
  failed.value = false
  announcement.value = ''
  try {
    await action()
    announcement.value = success
  } catch {
    failed.value = true
  } finally {
    busy.value = false
  }
}

async function move(id: HomeSectionId, destination: number, focus?: HTMLElement) {
  const from = sections.value.indexOf(id)
  if (from < 0 || from === destination || destination < 0 || destination >= sections.value.length) return
  const next = [...sections.value]
  next.splice(from, 1)
  next.splice(destination, 0, id)
  // Keep sections belonging to inactive roles in their slots.
  const visible = new Set(sections.value)
  let index = 0
  const updated = props.sectionOrder.order.value.map(section => visible.has(section) ? next[index++]! : section)
  await write(() => props.sectionOrder.save(updated), t('dashboard.home.sections.moved', {
    name: t(HOME_SECTIONS[id].label),
    position: destination + 1,
    total: next.length,
  }))
  if (focus && document.activeElement === document.body) {
    await nextTick()
    focus.focus()
  }
}

function moveBy(id: HomeSectionId, direction: number, event: Event) {
  void move(id, sections.value.indexOf(id) + direction, event.currentTarget as HTMLElement)
}

const list = 'home-section'
const { begin, cancel, preview, rowStyle, state } = useNavigationDrag(
  (source, target, after) => source.id !== target.id && target.list === list
    ? { ...target, edge: after ? 'after' : 'before' }
    : null,
  (source, target) => {
    const id = sections.value.find(section => section === source.id)
    const to = sections.value.findIndex(section => section === target.id)
    if (!id || to < 0) return
    const from = sections.value.indexOf(id)
    void move(id, to + Number(target.edge === 'after') - Number(from < to))
  },
)

function startDrag(id: HomeSectionId, event: PointerEvent) {
  if (!unavailable.value) begin(list, id, t(HOME_SECTIONS[id].label), event)
}

watch(() => props.active, active => { if (!active) cancel() })
</script>

<template>
  <section class="space-y-3">
    <p class="text-sm text-muted-foreground">{{ t('dashboard.home.sections.hint') }}</p>
    <ol class="space-y-1.5" :aria-label="t('dashboard.home.sections.title')" data-testid="home-section-order">
      <li
        v-for="(id, index) in sections"
        :key="id"
        class="sort-row flex min-w-0 items-center gap-1 rounded-lg border border-border bg-card px-1"
        :style="rowStyle(list, id)"
        :data-drop-zone="list"
        :data-drop-id="id"
        :data-placement="state(list, id)"
        :data-testid="`home-section-row-${id}`"
      >
        <button
          type="button"
          class="row-button drag-handle"
          :aria-label="t('settings.navigation.dragHandle', { label: t(HOME_SECTIONS[id].label) })"
          :aria-disabled="unavailable"
          :data-testid="`home-section-drag-${id}`"
          @pointerdown="startDrag(id, $event)"
          @keydown.up.prevent="moveBy(id, -1, $event)"
          @keydown.down.prevent="moveBy(id, 1, $event)"
        >
          <span class="grip-dots" aria-hidden="true" />
        </button>
        <div class="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-0.5 py-1 text-sm font-medium [overflow-wrap:anywhere]">
          <span>{{ t(HOME_SECTIONS[id].label) }}</span>
          <AppBadge v-if="!isWidgetEnabled(HOME_SECTIONS[id].widget)" variant="secondary">
            {{ t('settings.dashboard.hidden') }}
          </AppBadge>
        </div>
        <button
          v-for="direction in [-1, 1]"
          :key="direction"
          type="button"
          class="row-button pressable"
          :aria-disabled="unavailable || index + direction < 0 || index + direction >= sections.length"
          :aria-label="t(direction < 0 ? 'plugins.widgets.moveUp' : 'plugins.widgets.moveDown', { name: t(HOME_SECTIONS[id].label) })"
          :data-testid="`home-section-${direction < 0 ? 'up' : 'down'}-${id}`"
          @click="moveBy(id, direction, $event)"
        >
          <svg class="size-4" :class="{ 'rotate-180': direction > 0 }" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
            <path d="m5 12 5-5 5 5" />
          </svg>
        </button>
      </li>
    </ol>

    <div class="flex flex-wrap items-center justify-between gap-2">
      <p role="status" class="text-xs text-muted-foreground">{{ announcement }}</p>
      <AppButton
        size="sm"
        variant="outline"
        :disabled="unavailable || !sectionOrder.customized.value"
        data-testid="home-section-reset"
        @click="write(sectionOrder.reset, t('dashboard.home.sections.resetDone'))"
      >
        {{ t('settings.dashboard.resetDefault') }}
      </AppButton>
    </div>
    <p v-if="failed" role="alert" class="text-sm text-destructive">{{ t('dashboard.home.sections.saveError') }}</p>

    <Teleport to="body">
      <div
        v-if="preview"
        aria-hidden="true"
        class="drag-preview fixed pointer-events-none flex items-center gap-3 rounded-lg border border-primary bg-card px-4 text-sm font-medium shadow-lg"
        :style="{ left: preview.x + 'px', top: preview.y + 'px', width: preview.width + 'px', height: preview.height + 'px' }"
      >
        <span class="grip-dots text-muted-foreground" />
        <span class="truncate">{{ preview.label }}</span>
      </div>
    </Teleport>
  </section>
</template>

<style scoped>
.row-button {
  display: grid;
  place-items: center;
  flex: none;
  width: 2.75rem;
  height: 2.75rem;
  border-radius: 0.375rem;
  color: var(--app-muted-foreground);
}
.row-button[aria-disabled="true"] { opacity: 0.4; }
.row-button[aria-disabled="false"]:hover { background: var(--app-muted); color: var(--app-foreground); }
.drag-handle { cursor: grab; touch-action: none; }
.grip-dots {
  pointer-events: none;
  width: 12px;
  height: 18px;
  background: radial-gradient(circle, currentColor 1.5px, transparent 1.7px) 0 0 / 6px 6px;
}
.drag-preview { z-index: 1000; }
.sort-row[data-placement="dragging"] { border-style: dashed; border-color: var(--app-primary); }
.sort-row[data-placement="dragging"] > * { opacity: 0; }
:root[data-motion="full"] .sort-row { transition: transform var(--duration-fast) ease-out; }
</style>
