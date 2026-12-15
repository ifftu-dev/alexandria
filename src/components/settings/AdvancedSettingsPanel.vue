<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppInput, AppBadge } from '@/components/ui'
import { useSettings, type SettingEntry } from '@/composables/useSettings'
import {
  SETTINGS_TIERS,
  settingSource,
  useSettingsHub,
  type SettingsTier,
} from '@/composables/useSettingsHub'

const props = defineProps<{
  searchQuery?: string
}>()

const { t } = useI18n()
const { ready, initialize, setSetting } = useSettings()
const {
  tier,
  onlyFavorites,
  onlyChanged,
  roleLabel,
  changedEntries,
  changedCount,
  lastResetUndo,
  isFavorite,
  toggleFavorite,
  filterEntries,
  resetWithUndo,
  undoLastReset,
} = useSettingsHub()

const localQuery = ref('')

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

async function setBool(entry: SettingEntry, value: boolean) {
  await setSetting(entry.key, value ? 'true' : 'false')
}

async function setString(entry: SettingEntry, value: string) {
  await setSetting(entry.key, value)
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
  const keys = changedEntries.value.map((e) => e.key)
  await resetWithUndo(keys)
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
            :class="onlyFavorites ? 'border-primary bg-primary/10 text-primary' : 'border-border text-muted-foreground hover:text-foreground'"
            :aria-pressed="onlyFavorites"
            data-testid="settings-filter-favorites"
            @click="onlyFavorites = !onlyFavorites"
          >
            <span aria-hidden="true">★</span> {{ t('settings.hub.filterFavorites') }}
          </button>
          <button
            type="button"
            class="pressable min-h-11 rounded-lg border px-2.5 py-1 text-xs font-medium transition-colors md:min-h-0"
            :class="onlyChanged ? 'border-primary bg-primary/10 text-primary' : 'border-border text-muted-foreground hover:text-foreground'"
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
            v-if="changedCount > 0"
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
                    ? 'bg-primary/10 text-primary'
                    : 'bg-warning/15 text-warning-text'"
                :title="entry.scope === 'sync'
                  ? $t('settings.advanced.syncedTooltip')
                  : $t('settings.advanced.deviceTooltip')"
              >
                {{ sourceLabel(entry) }}
              </span>
              <code class="basis-full break-all text-xs text-muted-foreground/70">{{ entry.key }}</code>
            </div>
            <p class="text-xs text-muted-foreground mt-0.5">{{ entry.description }}</p>
          </div>

          <div class="flex w-full md:w-auto shrink-0 items-center gap-2">
            <!-- bool (immediate toggle) -->
            <label v-if="entry.kind === 'bool'" class="inline-flex min-h-11 min-w-11 items-center cursor-pointer">
              <input
                type="checkbox"
                :id="`setting-${entry.key}`"
                :checked="asBool(entry)"
                @change="setBool(entry, ($event.target as HTMLInputElement).checked)"
              >
            </label>

            <!-- string -->
            <AppInput
              v-else-if="entry.kind === 'string'"
              :id="`setting-${entry.key}`"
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
              :title="entry.current_value"
            >
              {{ entry.current_value.slice(0, 40) }}
            </code>

            <AppButton
              v-if="!entry.is_default"
              variant="ghost"
              size="xs"
              :data-testid="`setting-reset-${entry.key}`"
              @click="resetWithUndo([entry.key])"
            >
              {{ $t('settings.advanced.reset') }}
            </AppButton>
          </div>
        </div>
      </div>
    </div>

    <p class="text-xs text-muted-foreground px-1">
      {{ $t('settings.advanced.syncNote') }}
    </p>
  </div>
</template>
