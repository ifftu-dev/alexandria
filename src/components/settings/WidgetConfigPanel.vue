<script setup lang="ts">
/**
 * Widget configuration settings panel (Track 15).
 *
 * Lets the active profile configure which role-scoped widgets are enabled,
 * their display order, and per-widget options, with Save / Cancel / Reset.
 * Dashboard page layout rendering remains owned by the dashboard track.
 */

import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppBadge, AppButton, AppSwitch, EmptyState } from '@/components/ui'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useWidgetConfig } from '@/composables/useWidgetConfig'
import {
  cloneWidgetConfigMap,
  defaultEntryForDefinition,
  defaultWidgetConfigMap,
  moveWidgetOrder,
  resolveWidgetsForRoles,
  WIDGET_CONFIG_CATALOG,
  type WidgetConfigMap,
  type WidgetFieldSpec,
  type WidgetId,
} from '@/domain/widgetConfig'

const { t } = useI18n()
const { roles } = useAccountStatus()
const { configMap, saveConfig } = useWidgetConfig()

const draft = ref<WidgetConfigMap>(cloneWidgetConfigMap(configMap.value))
const dirty = ref(false)
const saving = ref(false)
const statusMessage = ref('')
const errorMessage = ref<string | null>(null)

watch(
  configMap,
  (latest) => {
    if (!dirty.value) {
      draft.value = cloneWidgetConfigMap(latest)
    }
  },
  { deep: true },
)

const draftWidgets = computed(() => resolveWidgetsForRoles(draft.value, roles.value))

const activeRoleLabels = computed(() =>
  roles.value.map((r) => t(`plugins.automation.roles.${r}`)).join(', '),
)

function setEnabled(id: WidgetId, enabled: boolean) {
  draft.value[id].enabled = enabled
  dirty.value = true
  statusMessage.value = ''
}

function setOption(id: WidgetId, key: string, value: boolean | number | string) {
  draft.value[id].options[key] = value
  dirty.value = true
  statusMessage.value = ''
}

function onNumberChange(id: WidgetId, field: Extract<WidgetFieldSpec, { kind: 'number' }>, raw: string) {
  const parsed = Number(raw)
  if (!Number.isFinite(parsed)) return
  const clamped = Math.min(field.max, Math.max(field.min, Math.round(parsed / field.step) * field.step))
  setOption(id, field.key, clamped)
}

function move(id: WidgetId, direction: 'up' | 'down') {
  draft.value = moveWidgetOrder(draft.value, roles.value, id, direction)
  dirty.value = true
  statusMessage.value = ''
}

function resetSingleDraft(id: WidgetId) {
  const def = WIDGET_CONFIG_CATALOG.find((d) => d.id === id)
  if (!def) return
  draft.value[id] = defaultEntryForDefinition(def)
  dirty.value = true
  statusMessage.value = ''
}

function resetAllDraft() {
  draft.value = defaultWidgetConfigMap()
  dirty.value = true
  statusMessage.value = ''
}

function cancelDraft() {
  draft.value = cloneWidgetConfigMap(configMap.value)
  dirty.value = false
  statusMessage.value = t('plugins.widgets.cancelledStatus')
}

async function saveDraft() {
  saving.value = true
  errorMessage.value = null
  try {
    await saveConfig(draft.value)
    dirty.value = false
    statusMessage.value = t('plugins.widgets.savedStatus')
  } catch (e) {
    errorMessage.value = String(e)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <section class="space-y-6" aria-labelledby="widget-config-heading">
    <header class="space-y-1">
      <h2 id="widget-config-heading" class="text-base font-semibold text-foreground">
        {{ t('plugins.widgets.heading') }}
      </h2>
      <p class="text-sm text-muted-foreground">
        {{ t('plugins.widgets.intro') }}
      </p>
      <p class="text-xs text-muted-foreground" data-testid="widget-role-scope">
        {{ t('plugins.widgets.roleScopeNote', { roles: activeRoleLabels }) }}
      </p>
    </header>

    <AppAlert v-if="errorMessage" variant="error" data-testid="widget-error">
      {{ errorMessage }}
    </AppAlert>

    <AppAlert v-if="dirty" variant="info" data-testid="widget-unsaved-banner">
      {{ t('plugins.widgets.unsavedBanner') }}
    </AppAlert>

    <EmptyState
      v-if="draftWidgets.length === 0"
      :title="t('plugins.widgets.emptyTitle')"
      :description="t('plugins.widgets.emptyDesc')"
    />

    <ul v-else class="space-y-4">
      <li
        v-for="(item, index) in draftWidgets"
        :key="item.definition.id"
        class="rounded-2xl border border-border bg-card/50 p-4 space-y-4"
        :data-testid="`widget-card-${item.definition.id}`"
      >
        <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
          <div class="min-w-0 flex-1 space-y-1">
            <div class="flex flex-wrap items-center gap-2">
              <h3 class="text-sm font-semibold text-foreground">
                {{ t(item.definition.titleKey) }}
              </h3>
              <AppBadge
                v-for="role in item.definition.allowedRoles"
                :key="`${item.definition.id}-${role}`"
                variant="secondary"
              >
                {{ t(`plugins.automation.roles.${role}`) }}
              </AppBadge>
            </div>
            <p class="text-xs text-muted-foreground">
              {{ t(item.definition.descriptionKey) }}
            </p>
          </div>

          <div class="flex flex-wrap items-center gap-2">
            <AppButton
              size="sm"
              variant="ghost"
              :disabled="index === 0"
              :aria-label="t('plugins.widgets.moveUp', { name: t(item.definition.titleKey) })"
              :data-testid="`widget-up-${item.definition.id}`"
              @click="move(item.definition.id, 'up')"
            >
              ↑
            </AppButton>
            <AppButton
              size="sm"
              variant="ghost"
              :disabled="index === draftWidgets.length - 1"
              :aria-label="t('plugins.widgets.moveDown', { name: t(item.definition.titleKey) })"
              :data-testid="`widget-down-${item.definition.id}`"
              @click="move(item.definition.id, 'down')"
            >
              ↓
            </AppButton>
            <AppSwitch
              :model-value="item.config.enabled"
              :label="`${t('plugins.widgets.enabledLabel')}: ${t(item.definition.titleKey)}`"
              :data-testid="`widget-toggle-${item.definition.id}`"
              @update:model-value="(v: boolean) => setEnabled(item.definition.id, v)"
            />
          </div>
        </div>

        <div
          v-if="item.config.enabled && item.definition.fields.length > 0"
          class="space-y-3 border-t border-border/50 pt-3"
        >
          <div
            v-for="field in item.definition.fields"
            :key="`${item.definition.id}-${field.key}`"
            class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between"
          >
            <label
              :for="`widget-${item.definition.id}-${field.key}`"
              class="text-sm text-foreground"
            >
              {{ t(field.labelKey) }}
            </label>

            <AppSwitch
              v-if="field.kind === 'toggle'"
              :model-value="Boolean(item.config.options[field.key])"
              :label="t(field.labelKey)"
              :data-testid="`widget-field-${item.definition.id}-${field.key}`"
              @update:model-value="(v: boolean) => setOption(item.definition.id, field.key, v)"
            />

            <select
              v-else-if="field.kind === 'select'"
              :id="`widget-${item.definition.id}-${field.key}`"
              :value="String(item.config.options[field.key] ?? field.defaultValue)"
              :data-testid="`widget-field-${item.definition.id}-${field.key}`"
              class="input sm:w-44"
              @change="setOption(item.definition.id, field.key, ($event.target as HTMLSelectElement).value)"
            >
              <option v-for="opt in field.options" :key="opt.value" :value="opt.value">
                {{ t(opt.labelKey) }}
              </option>
            </select>

            <input
              v-else
              :id="`widget-${item.definition.id}-${field.key}`"
              type="number"
              :min="field.min"
              :max="field.max"
              :step="field.step"
              :value="Number(item.config.options[field.key] ?? field.defaultValue)"
              :data-testid="`widget-field-${item.definition.id}-${field.key}`"
              class="input sm:w-28"
              @change="onNumberChange(item.definition.id, field, ($event.target as HTMLInputElement).value)"
            >
          </div>
        </div>

        <div class="flex justify-end border-t border-border/40 pt-2">
          <AppButton
            size="sm"
            variant="ghost"
            :data-testid="`widget-reset-${item.definition.id}`"
            @click="resetSingleDraft(item.definition.id)"
          >
            {{ t('plugins.widgets.resetWidget') }}
          </AppButton>
        </div>
      </li>
    </ul>

    <div class="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-4">
      <AppButton variant="ghost" size="sm" data-testid="widget-reset-all" @click="resetAllDraft">
        {{ t('plugins.widgets.resetAll') }}
      </AppButton>

      <div class="flex flex-wrap items-center gap-2">
        <AppButton
          variant="outline"
          size="sm"
          :disabled="!dirty || saving"
          data-testid="widget-cancel"
          @click="cancelDraft"
        >
          {{ t('plugins.widgets.cancel') }}
        </AppButton>
        <AppButton
          variant="primary"
          size="sm"
          :disabled="!dirty"
          :loading="saving"
          data-testid="widget-save"
          @click="saveDraft"
        >
          {{ t('plugins.widgets.save') }}
        </AppButton>
      </div>
    </div>

    <p v-if="statusMessage" class="text-xs text-success-text" role="status" aria-live="polite" data-testid="widget-status">
      {{ statusMessage }}
    </p>
  </section>
</template>
