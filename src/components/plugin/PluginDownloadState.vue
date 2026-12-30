<script setup lang="ts">
/**
 * What an activity shows in its place while its plugin is not on this device
 * yet: downloading (with progress), waiting for Wi-Fi on a metered
 * connection, waiting for a connection, or short of space. Presentational:
 * `PluginHost` decides the state and acts on `download-now` / `retry`.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import PluginProgressCard from './PluginProgressCard.vue'
import { formatDownloadSize } from '@/composables/useNetwork'

export type DownloadView = 'downloading' | 'wifi' | 'offline' | 'unavailable' | 'space'

const props = defineProps<{
  state: DownloadView
  /** The plugin's display name. */
  name: string
  /** Bytes the activity needs to download. */
  bytes: number
  /** Bytes downloaded so far (`downloading`). */
  done?: number
  /** Extra free bytes the device needs (`space`). */
  needed?: number
}>()

const emit = defineEmits<{ 'download-now': []; retry: [] }>()

const { t, locale } = useI18n()

const size = computed(() => formatDownloadSize(props.bytes, locale.value))
const pct = computed(() =>
  props.bytes > 0 ? Math.min(100, Math.round(((props.done ?? 0) / props.bytes) * 100)) : 0,
)
/** "4.1 of 7.3 MB": the downloaded part in the total's unit. */
const progressText = computed(() => {
  const large = props.bytes >= 1_000_000
  const done = new Intl.NumberFormat(locale.value, {
    minimumFractionDigits: large ? 1 : 0,
    maximumFractionDigits: large ? 1 : 0,
  }).format((props.done ?? 0) / (large ? 1_000_000 : 1_000))
  return t('plugins.host.download.progress', { done, total: size.value })
})
</script>

<template>
  <!-- Downloading uses the shared progress card, the same one plugins show
       while they set up (alex.progress). -->
  <div
    v-if="state === 'downloading'"
    class="flex min-h-40 items-center justify-center px-4 py-6"
    data-download-state="downloading"
  >
    <PluginProgressCard
      :title="$t('plugins.host.download.downloadingTitle', { name })"
      :detail="progressText"
      :fraction="pct / 100"
    />
  </div>
  <div
    v-else
    class="flex min-h-40 flex-col items-center justify-center gap-2 rounded-xl border border-border bg-card px-4 py-6 text-center"
    :data-download-state="state"
    role="status"
  >
    <!-- Icons: Wi-Fi, Wi-Fi crossed out, source unreachable, storage. -->
    <svg class="h-7 w-7 shrink-0 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
      <path v-if="state === 'wifi'" stroke-linecap="round" stroke-linejoin="round" d="M2.5 9a14 14 0 0119 0M5.5 12.5a9.5 9.5 0 0113 0M8.5 16a5 5 0 017 0M12 19.5h.01" />
      <path v-else-if="state === 'offline'" stroke-linecap="round" stroke-linejoin="round" d="M3 3l18 18M8.5 16a5 5 0 017 0M5.5 12.5a9.5 9.5 0 014.1-2.3M2.5 9a14 14 0 015-3.1M14.5 10.2a9.5 9.5 0 014 2.3M12 19.5h.01" />
      <path v-else-if="state === 'unavailable'" stroke-linecap="round" stroke-linejoin="round" d="M12 8v4m0 4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0Z" />
      <template v-else>
        <rect x="3" y="6" width="18" height="12" rx="2" />
        <path stroke-linecap="round" d="M7 14h4" />
      </template>
    </svg>

    <template v-if="state === 'wifi'">
      <p class="text-sm font-semibold text-foreground">{{ $t('plugins.host.download.wifiTitle') }}</p>
      <p class="max-w-xs text-xs text-muted-foreground">{{ $t('plugins.host.download.wifiBody', { name, size }) }}</p>
      <AppButton size="sm" variant="outline" class="mt-1" data-testid="plugin-download-now" @click="emit('download-now')">
        {{ $t('plugins.host.download.downloadNow') }}
      </AppButton>
    </template>

    <template v-else-if="state === 'offline'">
      <p class="text-sm font-semibold text-foreground">{{ $t('plugins.host.download.offlineTitle') }}</p>
      <p class="max-w-xs text-xs text-muted-foreground">{{ $t('plugins.host.download.offlineBody', { size }) }}</p>
    </template>

    <template v-else-if="state === 'unavailable'">
      <p class="text-sm font-semibold text-foreground">{{ $t('plugins.host.download.unavailableTitle', { name }) }}</p>
      <p class="max-w-xs text-xs text-muted-foreground">{{ $t('plugins.host.download.unavailableBody') }}</p>
      <AppButton size="sm" variant="outline" class="mt-1" data-testid="plugin-download-retry" @click="emit('retry')">
        {{ $t('plugins.host.download.tryAgain') }}
      </AppButton>
    </template>

    <template v-else>
      <p class="text-sm font-semibold text-foreground">{{ $t('plugins.host.download.spaceTitle') }}</p>
      <p class="max-w-xs text-xs text-muted-foreground">
        {{ $t('plugins.host.download.spaceBody', { name, size, needed: formatDownloadSize(needed ?? 0, locale) }) }}
      </p>
      <AppButton size="sm" variant="outline" class="mt-1" data-testid="plugin-download-retry" @click="emit('retry')">
        {{ $t('plugins.host.download.tryAgain') }}
      </AppButton>
    </template>
  </div>
</template>
