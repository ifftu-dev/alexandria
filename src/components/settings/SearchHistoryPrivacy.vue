<script setup lang="ts">
// Settings → Security → Privacy: the device-scoped `search.remember_recent`
// switch and Clear search history, over the search palette's history store.
// The rules live in the backend: turning the switch off clears the store in
// the same action, and while it is off the list command returns nothing.
// Both destructive actions ask first; Settings has nowhere to show Undo.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppSwitch, ConfirmDialog } from '@/components/ui'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useLocalApi } from '@/composables/useLocalApi'
import { useSetting } from '@/composables/useSettings'
import type { SearchHistory } from '@/types'

const { t } = useI18n()
const { invoke } = useLocalApi()
const remember = useSetting<boolean>('search.remember_recent')

const searches = ref(0)
const items = ref(0)
/** Searches or opened items: both go when the switch turns off or on Clear. */
const stored = computed(() => searches.value + items.value > 0)
const enabled = computed(() => remember.ref.value ?? true)
const asking = ref<'off' | 'clear' | null>(null)
const busy = ref(false)
const error = ref('')

async function refresh() {
  const session = getProfileSessionToken()
  try {
    const rows = await invoke<SearchHistory>('search_history_list')
    if (session !== getProfileSessionToken()) return
    searches.value = rows.searches.length
    items.value = rows.items.length
    return stored.value
  } catch (e) {
    if (session === getProfileSessionToken()) error.value = t('settings.security.searchHistory.failed', { msg: String(e) })
  }
}

onMounted(refresh)

/** Run one change, then count again from the store. */
async function change(action: () => Promise<unknown>) {
  const session = getProfileSessionToken()
  busy.value = true
  error.value = ''
  try {
    await action()
  } catch (e) {
    if (session === getProfileSessionToken()) error.value = t('settings.security.searchHistory.failed', { msg: String(e) })
  } finally {
    if (session === getProfileSessionToken()) {
      busy.value = false
      asking.value = null
      await refresh()
    }
  }
}

async function onRememberChange(value: boolean) {
  if (!value) {
    const session = getProfileSessionToken()
    busy.value = true
    error.value = ''
    const hasHistory = await refresh()
    busy.value = false
    if (session !== getProfileSessionToken() || hasHistory === undefined) return
    if (hasHistory) {
      asking.value = 'off'
      return
    }
  }
  await change(() => remember.set(value))
}
</script>

<template>
  <div class="divide-y divide-border/50 rounded-lg border border-border">
    <div class="privacy-row flex items-center justify-between gap-4 p-4">
      <p class="text-sm font-medium text-foreground">
        {{ $t('settings.security.searchHistory.remember') }}
      </p>
      <AppSwitch
        :model-value="enabled"
        :disabled="busy"
        :label="$t('settings.security.searchHistory.remember')"
        @update:model-value="onRememberChange"
      />
    </div>
    <div class="privacy-row flex items-center justify-between gap-4 p-4">
      <div class="min-w-0">
        <p class="text-sm font-medium text-foreground">{{ $t('settings.security.searchHistory.title') }}</p>
        <p class="text-xs text-muted-foreground" aria-live="polite">
          {{ $t('settings.security.searchHistory.count', { count: searches }, searches) }}
        </p>
      </div>
      <AppButton variant="outline" size="sm" :disabled="!stored || busy" @click="asking = 'clear'">
        {{ $t('settings.security.searchHistory.clear') }}
      </AppButton>
    </div>
    <div class="space-y-1 p-4 text-xs text-muted-foreground">
      <p>{{ $t('settings.security.searchHistory.whereKept') }}</p>
      <p>{{ $t('settings.security.searchHistory.whatIsKept') }}</p>
      <p v-if="error" class="text-destructive" role="alert">{{ error }}</p>
    </div>

    <ConfirmDialog
      :open="asking === 'off'"
      :title="$t('settings.security.searchHistory.offTitle')"
      :message="$t('settings.security.searchHistory.offMessage')"
      :confirm-label="$t('settings.security.searchHistory.offConfirm')"
      confirm-variant="danger"
      :loading="busy"
      @confirm="change(() => remember.set(false))"
      @cancel="asking = null"
    />
    <ConfirmDialog
      :open="asking === 'clear'"
      :title="$t('settings.security.searchHistory.clearTitle')"
      :message="$t('settings.security.searchHistory.clearMessage')"
      :confirm-label="$t('settings.security.searchHistory.clearConfirm')"
      confirm-variant="danger"
      :loading="busy"
      @confirm="change(() => invoke('search_history_clear'))"
      @cancel="asking = null"
    />
  </div>
</template>

<style scoped>
/* On a phone the button drops below its label when the row runs out of room. */
@media (max-width: 767px) {
  .privacy-row { flex-wrap: wrap; }
  .privacy-row > div { flex: 1 1 12rem; }
}
</style>
