<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppBadge, AppButton, AppInput, AppModal } from '@/components/ui'
import { useSettings, type SettingEntry } from '@/composables/useSettings'
import {
  SETTINGS_TIERS,
  dedicatedSectionForSetting,
  isSettingBulkResettable,
  isSettingProtected,
  isSettingRawEditable,
  isSettingSecret,
  settingSource,
  useSettingsHub,
  type SettingsTier,
} from '@/composables/useSettingsHub'

const props = defineProps<{
  searchQuery?: string
}>()

const emit = defineEmits<{
  (e: 'open-section', sectionId: string): void
}>()

const { t } = useI18n()
const { ready, initialize, setSetting } = useSettings()
const {
  tier,
  onlyFavorites,
  onlyChanged,
  roleLabel,
  bulkResettableChangedEntries,
  changedCount,
  lastResetUndo,
  lastResetSkippedProtected,
  lastUndoStaleKeys,
  resetError,
  isFavorite,
  toggleFavorite,
  filterEntries,
  resetWithUndo,
  undoLastReset,
} = useSettingsHub()

const localQuery = ref('')
const writeError = ref<string | null>(null)
const pendingProtectedReset = ref<SettingEntry | null>(null)

onMounted(async () => {
  await initialize()
})

const effectiveQuery = computed(() => props.searchQuery || localQuery.value)

const filtered = computed<SettingEntry[]>(() => filterEntries(effectiveQuery.value))

const grouped = computed<Record<string, SettingEntry[]>>(() => {
  const out: Record<string, SettingEntry[]> = {}
  for (const e of filtered.value) {
    if (!out[e.category]) out[e.category] = []
    out[e.category]!.push(e)
  }
  return out
})

function asBool(entry: SettingEntry): boolean {
  return entry.current_value === 'true' || entry.current_value === '1'
}

function displayValue(entry: SettingEntry): string {
  if (isSettingSecret(entry)) {
    return entry.current_value ? '••••••••' : t('settings.hub.secretUnset')
  }
  if (entry.kind === 'json') {
    return entry.current_value.slice(0, 40)
  }
  return entry.current_value
}

async function setBool(entry: SettingEntry, value: boolean) {
  if (!isSettingRawEditable(entry)) return
  writeError.value = null
  try {
    await setSetting(entry.key, value ? 'true' : 'false', { fromRawEditor: true })
  } catch (err) {
    writeError.value = err instanceof Error ? err.message : String(err)
  }
}

async function setString(entry: SettingEntry, value: string) {
  if (!isSettingRawEditable(entry)) return
  writeError.value = null
  try {
    await setSetting(entry.key, value, { fromRawEditor: true })
  } catch (err) {
    writeError.value = err instanceof Error ? err.message : String(err)
  }
}

function tierLabel(mode: SettingsTier): string {
  if (mode === 'essentials') return t('settings.hub.tierEssentials')
  if (mode === 'advanced') return t('settings.hub.tierAdvanced')
  return t('settings.hub.tierAll')
}

function sourceLabel(entry: SettingEntry): string {
  const src = settingSource(entry)
  if (src === 'profile-sync') return t('settings.hub.sourceProfileSync')
  if (src === 'profile-device') return t('settings.hub.sourceProfileDevice')
  return t('settings.hub.sourceDefault')
}

async function resetAllChanged() {
  writeError.value = null
  const keys = bulkResettableChangedEntries.value.map((e) => e.key)
  await resetWithUndo(keys)
}

async function handleSingleReset(entry: SettingEntry) {
  if (!isSettingRawEditable(entry)) return
  writeError.value = null
  if (isSettingProtected(entry)) {
    pendingProtectedReset.value = entry
    return
  }
  if (isSettingBulkResettable(entry)) {
    await resetWithUndo([entry.key])
  }
}

async function confirmProtectedReset() {
  const target = pendingProtectedReset.value
  if (!target) return
  pendingProtectedReset.value = null
  writeError.value = null
  try {
    await resetWithUndo([target.key], {
      includeProtected: true,
      confirmedRelaxation: true,
    })
  } catch (err) {
    writeError.value = err instanceof Error ? err.message : String(err)
  }
}

function openDedicatedPanel(entry: SettingEntry) {
  const section = dedicatedSectionForSetting(entry)
  if (section) emit('open-section', section)
}
</script>

<template>
  <div v-if="!ready" class="p-6 text-sm text-muted-foreground">{{ $t('settings.advanced.loading') }}</div>
  <div v-else class="space-y-5">
    <span id="advanced-fav-action" hidden>{{ t('settings.hub.favoriteAdd') }}</span>
    <!-- Filter & Tier Controls -->
    <div class="rounded-xl border border-border bg-card p-3.5 space-y-3">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="inline-flex rounded-lg border border-border bg-muted/40 p-0.5" role="group" :aria-label="t('settings.hub.tierLabel')">
          <button
            v-for="mode in SETTINGS_TIERS"
            :key="mode"
            type="button"
            class="min-h-11 min-w-11 rounded-md px-2.5 py-1 text-xs font-medium transition-colors md:min-h-0 md:min-w-0"
            :aria-pressed="tier === mode && !onlyFavorites && !onlyChanged"
            :class="tier === mode && !onlyFavorites && !onlyChanged
              ? 'bg-card text-foreground shadow-xs'
              : 'text-muted-foreground hover:text-foreground'"
            :data-testid="`settings-tier-${mode}`"
            @click="tier = mode; onlyFavorites = false; onlyChanged = false"
          >
            {{ tierLabel(mode) }}
          </button>
        </div>

        <div class="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            class="pressable min-h-11 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors md:min-h-0"
            :class="onlyFavorites ? 'border-primary bg-primary/10 text-primary-text' : 'border-border text-muted-foreground hover:text-foreground'"
            :aria-pressed="onlyFavorites"
            data-testid="settings-filter-favorites"
            @click="onlyFavorites = !onlyFavorites"
          >
            <span aria-hidden="true">★</span> {{ t('settings.hub.filterFavorites') }}
          </button>
          <button
            type="button"
            class="pressable min-h-11 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors md:min-h-0"
            :class="onlyChanged ? 'border-primary bg-primary/10 text-primary-text' : 'border-border text-muted-foreground hover:text-foreground'"
            :aria-pressed="onlyChanged"
            data-testid="settings-filter-changed"
            @click="onlyChanged = !onlyChanged"
          >
            {{ t('settings.hub.filterChanged', { count: changedCount }) }}
          </button>
          <AppBadge variant="secondary">{{ t('settings.hub.roleBadge', { role: roleLabel }) }}</AppBadge>
        </div>
      </div>

      <div class="flex flex-wrap items-center justify-between gap-2">
        <AppInput
          v-if="!searchQuery"
          v-model="localQuery"
          :placeholder="t('settings.nav.searchPlaceholder')"
          class="min-w-0 flex-1"
          data-testid="advanced-search-input"
        />
        <div class="flex items-center gap-2">
          <AppButton
            v-if="lastResetUndo"
            variant="outline"
            size="xs"
            data-testid="settings-undo-reset"
            @click="undoLastReset"
          >
            {{ t('settings.hub.undo') }}
          </AppButton>
          <AppButton
            v-if="bulkResettableChangedEntries.length > 0"
            variant="ghost"
            size="xs"
            data-testid="settings-reset-all-changed"
            @click="resetAllChanged"
          >
            {{ t('settings.hub.resetAllChanged') }}
          </AppButton>
        </div>
      </div>
    </div>

    <AppAlert
      v-if="writeError || resetError"
      variant="error"
      data-testid="settings-policy-error"
    >
      {{ writeError || resetError }}
    </AppAlert>

    <AppAlert
      v-if="lastUndoStaleKeys.length > 0"
      variant="warning"
      data-testid="settings-undo-stale-warning"
    >
      {{ t('settings.hub.undoStaleWarning', { count: lastUndoStaleKeys.length }) }}
    </AppAlert>

    <AppAlert
      v-if="lastResetSkippedProtected.length > 0"
      variant="info"
      data-testid="settings-reset-protected-notice"
    >
      {{ t('settings.hub.protectedSkippedNotice', { count: lastResetSkippedProtected.length }) }}
    </AppAlert>

    <!-- Empty filter states -->
    <p v-if="onlyFavorites && filtered.length === 0" class="rounded-xl border border-dashed border-border p-6 text-center text-xs text-muted-foreground">
      {{ t('settings.hub.noFavorites') }}
    </p>
    <p v-else-if="onlyChanged && filtered.length === 0" class="rounded-xl border border-dashed border-border p-6 text-center text-xs text-muted-foreground">
      {{ t('settings.hub.noChanged') }}
    </p>

    <!-- Grouped settings -->
    <div
      v-for="(group, category) in grouped"
      :key="category"
      class="card p-4"
    >
      <h3 class="text-sm font-semibold text-foreground mb-3">{{ category }}</h3>
      <div class="space-y-4">
        <div
          v-for="entry in group"
          :key="entry.key"
          class="flex flex-col md:flex-row md:items-start md:justify-between gap-3 border-b border-border/50 pb-4 last:border-0 last:pb-0"
          :data-testid="`setting-row-${entry.key}`"
        >
          <div class="flex-1 min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                class="flex h-11 w-11 shrink-0 items-center justify-center rounded-md text-sm leading-none transition-colors md:h-auto md:w-auto"
                :class="isFavorite(entry.key) ? 'text-warning' : 'text-muted-foreground/40 hover:text-muted-foreground'"
                :aria-labelledby="`advanced-fav-action setting-label-${entry.key}`"
                :aria-pressed="isFavorite(entry.key)"
                :data-testid="`setting-fav-${entry.key}`"
                @click="toggleFavorite(entry.key)"
              >
                <span aria-hidden="true">{{ isFavorite(entry.key) ? '★' : '☆' }}</span>
              </button>
              <label :id="`setting-label-${entry.key}`" :for="`setting-${entry.key}`" class="text-sm font-medium text-foreground">{{ entry.label }}</label>
              <span
                class="text-[10px] uppercase tracking-wide rounded px-1.5 py-0.5"
                :class="entry.is_default
                  ? 'bg-muted text-muted-foreground'
                  : entry.scope === 'sync'
                    ? 'bg-primary/10 text-primary-text'
                    : 'bg-warning/15 text-warning-text'"
                :title="entry.scope === 'sync'
                  ? $t('settings.advanced.syncedTooltip')
                  : $t('settings.advanced.deviceTooltip')"
              >
                {{ sourceLabel(entry) }}
              </span>
              <AppBadge
                v-if="isSettingProtected(entry)"
                variant="secondary"
                :data-testid="`setting-protected-badge-${entry.key}`"
              >
                {{ t('settings.hub.protectedBadge') }}
              </AppBadge>
              <code class="basis-full break-all text-xs text-muted-foreground/70">{{ entry.key }}</code>
            </div>
            <p class="text-xs text-muted-foreground mt-0.5">{{ entry.description }}</p>
          </div>

          <div class="flex w-full md:w-auto shrink-0 items-center gap-2">
            <!-- Protected / dedicated-panel-only settings cannot be bypassed in the raw editor -->
            <template v-if="!isSettingRawEditable(entry)">
              <code
                class="text-xs text-muted-foreground bg-muted/40 px-2 py-1 rounded max-w-[14rem] truncate"
                :data-testid="`setting-readonly-value-${entry.key}`"
              >
                {{ displayValue(entry) }}
              </code>
              <AppButton
                v-if="dedicatedSectionForSetting(entry)"
                variant="outline"
                size="xs"
                :data-testid="`setting-open-panel-${entry.key}`"
                @click="openDedicatedPanel(entry)"
              >
                {{ t('settings.hub.manageInPanel') }}
              </AppButton>
              <span
                v-else
                class="text-xs text-muted-foreground"
                :data-testid="`setting-dedicated-only-${entry.key}`"
              >
                {{ t('settings.hub.dedicatedPanelOnly') }}
              </span>
            </template>

            <template v-else>
              <!-- bool (immediate toggle) -->
              <label v-if="entry.kind === 'bool'" class="inline-flex min-h-11 min-w-11 items-center cursor-pointer">
                <input
                  type="checkbox"
                  :id="`setting-${entry.key}`"
                  :checked="asBool(entry)"
                  @change="setBool(entry, ($event.target as HTMLInputElement).checked)"
                >
              </label>

              <!-- string (masked for secrets) -->
              <AppInput
                v-else-if="entry.kind === 'string'"
                :id="`setting-${entry.key}`"
                :type="isSettingSecret(entry) ? 'password' : 'text'"
                :model-value="entry.current_value"
                class="min-w-0 flex-1 md:w-48"
                @update:model-value="(v: string) => setString(entry, v)"
              />

              <!-- int / float -->
              <AppInput
                v-else-if="entry.kind === 'int' || entry.kind === 'float'"
                :id="`setting-${entry.key}`"
                :model-value="entry.current_value"
                type="number"
                class="min-w-0 flex-1 md:w-32"
                @update:model-value="(v: string) => setString(entry, v)"
              />

              <!-- json -->
              <code
                v-else
                class="text-xs text-muted-foreground bg-muted/40 px-2 py-1 rounded max-w-[14rem] truncate"
                :title="isSettingSecret(entry) ? undefined : entry.current_value"
              >
                {{ displayValue(entry) }}
              </code>

              <AppButton
                v-if="!entry.is_default"
                variant="ghost"
                size="xs"
                :data-testid="`setting-reset-${entry.key}`"
                @click="handleSingleReset(entry)"
              >
                {{ $t('settings.advanced.reset') }}
              </AppButton>
            </template>
          </div>
        </div>
      </div>
    </div>

    <p class="text-xs text-muted-foreground px-1">
      {{ $t('settings.advanced.syncNote') }}
    </p>

    <AppModal
      :open="pendingProtectedReset !== null"
      :title="t('settings.hub.confirmRelaxTitle')"
      max-width="26rem"
      @close="pendingProtectedReset = null"
    >
      <p class="text-sm text-muted-foreground mb-4">
        {{ t('settings.hub.confirmRelaxBody', { label: pendingProtectedReset?.label ?? '' }) }}
      </p>
      <div class="flex justify-end gap-2">
        <AppButton variant="ghost" size="sm" @click="pendingProtectedReset = null">
          {{ t('common.cancel') }}
        </AppButton>
        <AppButton
          variant="primary"
          size="sm"
          data-testid="settings-confirm-protected-reset"
          @click="confirmProtectedReset"
        >
          {{ t('settings.hub.confirmRelaxAction') }}
        </AppButton>
      </div>
    </AppModal>
  </div>
</template>
