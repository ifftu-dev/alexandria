<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppBadge } from '@/components/ui'
import {
  DEFAULT_HOME_WIDGET_ORDER,
  useHomeLayout,
  type HomeWidgetId,
  type HomeWidgetsConfig,
} from '@/composables/useHomeLayout'

const { t } = useI18n()
const { config, saveWidgets, resetWidgets } = useHomeLayout()

const draft = ref<HomeWidgetsConfig>({
  order: [...config.value.order],
  hidden: [...config.value.hidden],
})
const previousSaved = ref<HomeWidgetsConfig | null>(null)
const saving = ref(false)
const draggedId = ref<HomeWidgetId | null>(null)

watch(
  config,
  (val) => {
    draft.value = { order: [...val.order], hidden: [...val.hidden] }
  },
  { deep: true },
)

const isDirty = computed(
  () => JSON.stringify(draft.value) !== JSON.stringify(config.value),
)

const allHidden = computed(
  () => draft.value.order.every((id) => draft.value.hidden.includes(id)),
)

function moveWidget(id: HomeWidgetId, delta: -1 | 1) {
  const list = [...draft.value.order]
  const idx = list.indexOf(id)
  const target = idx + delta
  if (idx < 0 || target < 0 || target >= list.length) return
  list.splice(idx, 1)
  list.splice(target, 0, id)
  draft.value.order = list
}

function toggleHidden(id: HomeWidgetId) {
  const set = new Set(draft.value.hidden)
  if (set.has(id)) set.delete(id)
  else set.add(id)
  draft.value.hidden = [...set]
}

function onDragStart(id: HomeWidgetId, event: DragEvent) {
  draggedId.value = id
  event.dataTransfer?.setData('text/plain', id)
  if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move'
}

function onDrop(targetId: HomeWidgetId) {
  const src = draggedId.value
  draggedId.value = null
  if (!src || src === targetId) return
  const list = [...draft.value.order]
  const fromIdx = list.indexOf(src)
  const toIdx = list.indexOf(targetId)
  if (fromIdx < 0 || toIdx < 0) return
  list.splice(fromIdx, 1)
  list.splice(toIdx, 0, src)
  draft.value.order = list
}

async function save() {
  saving.value = true
  previousSaved.value = { order: [...config.value.order], hidden: [...config.value.hidden] }
  try {
    await saveWidgets(draft.value)
  } finally {
    saving.value = false
  }
}

function cancel() {
  draft.value = { order: [...config.value.order], hidden: [...config.value.hidden] }
}

async function undo() {
  if (!previousSaved.value) return
  const prev = previousSaved.value
  previousSaved.value = null
  saving.value = true
  try {
    await saveWidgets(prev)
  } finally {
    saving.value = false
  }
}

async function reset() {
  previousSaved.value = { order: [...config.value.order], hidden: [...config.value.hidden] }
  saving.value = true
  try {
    await resetWidgets()
    draft.value = { order: [...DEFAULT_HOME_WIDGET_ORDER], hidden: [] }
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="space-y-4" data-settings-group="dashboard">
    <div>
      <h4 class="settings-group-title">{{ t('settings.dashboard.title') }}</h4>
      <p class="text-xs text-muted-foreground">{{ t('settings.dashboard.subtitle') }}</p>
    </div>

    <div class="rounded-xl border border-border bg-card p-4 space-y-3">
      <div class="flex items-center justify-between">
        <span class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('settings.dashboard.widgetOrder') }}
        </span>
        <span class="text-[11px] text-muted-foreground">{{ t('settings.navigation.dragHint') }}</span>
      </div>

      <ul class="space-y-2">
        <li
          v-for="(id, idx) in draft.order"
          :key="id"
          draggable="true"
          class="flex items-center justify-between gap-2 rounded-lg border border-border bg-background/60 px-3 py-2 text-sm cursor-grab"
          :class="draft.hidden.includes(id) ? 'opacity-60' : ''"
          :data-testid="`home-widget-row-${id}`"
          @dragstart="onDragStart(id, $event)"
          @dragover.prevent
          @drop.prevent="onDrop(id)"
        >
          <div class="flex items-center gap-2 min-w-0">
            <span class="text-xs font-mono text-muted-foreground">{{ idx + 1 }}</span>
            <span class="truncate font-medium text-foreground">{{ t(`settings.dashboard.widgets.${id}`) }}</span>
            <AppBadge :variant="draft.hidden.includes(id) ? 'secondary' : 'success'">
              {{ draft.hidden.includes(id) ? t('settings.dashboard.hidden') : t('settings.dashboard.visible') }}
            </AppBadge>
          </div>
          <div class="flex items-center gap-1 shrink-0">
            <AppButton
              variant="ghost"
              size="xs"
              :disabled="idx === 0"
              :aria-label="t('settings.navigation.moveUp')"
              :data-testid="`home-widget-up-${id}`"
              @click="moveWidget(id, -1)"
            >
              ↑
            </AppButton>
            <AppButton
              variant="ghost"
              size="xs"
              :disabled="idx >= draft.order.length - 1"
              :aria-label="t('settings.navigation.moveDown')"
              :data-testid="`home-widget-down-${id}`"
              @click="moveWidget(id, 1)"
            >
              ↓
            </AppButton>
            <AppButton
              variant="outline"
              size="xs"
              :data-testid="`home-widget-toggle-${id}`"
              @click="toggleHidden(id)"
            >
              {{ draft.hidden.includes(id) ? t('settings.navigation.showItem') : t('settings.navigation.hideItem') }}
            </AppButton>
          </div>
        </li>
      </ul>

      <p v-if="allHidden" class="text-xs text-warning-text">
        {{ t('settings.dashboard.allHiddenWarning') }}
      </p>

      <div class="flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-3">
        <AppButton v-if="previousSaved" variant="ghost" size="sm" data-testid="home-widget-undo" @click="undo">
          {{ t('settings.dashboard.undo') }}
        </AppButton>
        <AppButton variant="ghost" size="sm" data-testid="home-widget-reset" @click="reset">
          {{ t('settings.dashboard.resetDefault') }}
        </AppButton>
        <AppButton v-if="isDirty" variant="outline" size="sm" data-testid="home-widget-cancel" @click="cancel">
          {{ t('settings.dashboard.cancel') }}
        </AppButton>
        <AppButton size="sm" :disabled="!isDirty || saving" :loading="saving" data-testid="home-widget-save" @click="save">
          {{ t('settings.dashboard.saveLayout') }}
        </AppButton>
      </div>
    </div>
  </div>
</template>
