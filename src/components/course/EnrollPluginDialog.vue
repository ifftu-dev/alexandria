<script lang="ts">
// Shared types (exported for the parent that orchestrates install + enroll).
export interface RequiredPlugin {
  /** Manifest id; the course needs a version of it at least `min_version`. */
  plugin_id: string
  min_version: string
  name: string
  icon_path: string | null
  scope: string
  /** False when neither an installed plugin nor one this app ships meets
   *  `min_version`: its activities will not run. */
  available: boolean
  installed: boolean
  /** Bytes enrolling downloads for it (shared files counted once, files
   *  already on this device not at all); the course's download size is the
   *  sum. */
  size_bytes: number
}

export interface PluginProgress {
  step: string // "installing" | "done" | "failed"
  index: number
  total: number
}
</script>

<script setup lang="ts">
// Enrollment pre-flight dialog. Lists the activities a course uses with what
// each downloads, and the total. On mobile data a download over 20 MB waits
// for Wi-Fi: the primary action enrolls and defers it (`defer`), "Download
// now" downloads at once (`continue`). Presentational only — the parent owns
// the download + enroll orchestration and passes `installing` / `progress` /
// `error`.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppModal, AppButton, AppSpinner } from '@/components/ui'
import { formatDownloadSize, waitsForWifi } from '@/composables/useNetwork'

const props = defineProps<{
  open: boolean
  plugins: RequiredPlugin[]
  installing: boolean
  progress: Record<string, PluginProgress>
  error: string | null
  /** The device is on mobile data (or a hotspot). */
  metered?: boolean
}>()

const emit = defineEmits<{ continue: []; defer: []; cancel: [] }>()

const { locale } = useI18n()

// Zero bytes is not "installed": the files may be in the device's shared store
// (another profile, a course just left) and still need setting up here.
const downloadCount = computed(() => props.plugins.filter(p => !p.installed && p.size_bytes > 0).length)
const totalBytes = computed(() => props.plugins.reduce((sum, p) => sum + (p.installed ? 0 : p.size_bytes), 0))
const unavailableCount = computed(() => props.plugins.filter(p => !p.available).length)
const needsSetup = computed(() => props.plugins.some(p => p.available && !p.installed))
/** Enrolling waits for Wi-Fi to download unless the learner says otherwise. */
const wifiGate = computed(() => waitsForWifi(totalBytes.value, props.metered ?? false))

const size = (bytes: number) => formatDownloadSize(bytes, locale.value)

// A plugin's live status: installed, its in-flight step, or what it needs.
function statusOf(p: RequiredPlugin): 'onDevice' | 'installing' | 'failed' | 'unavailable' | 'noDownload' | 'pending' {
  const step = props.progress[p.plugin_id]?.step
  if (step === 'failed') return 'failed'
  if (step === 'installing') return 'installing'
  if (step === 'done' || p.installed) return 'onDevice'
  if (!p.available) return 'unavailable'
  return p.size_bytes === 0 ? 'noDownload' : 'pending'
}

// How much of this batch is finished. The batch, not the list, sets the total:
// it leaves out installed plugins and includes dependencies the list does not
// name. Rounded down, so the bar is full only when everything is done.
const progressPct = computed(() => {
  const steps = Object.values(props.progress)
  const total = Math.max(0, ...steps.map(s => s.total))
  if (total === 0) return 0
  const done = steps.filter(s => s.step === 'done').length
  return Math.min(100, Math.floor((done / total) * 100))
})
</script>

<template>
  <AppModal :open="open" :title="$t('courses.enrollPlugins.title')" @close="!installing && emit('cancel')">
    <p v-if="downloadCount > 0 || needsSetup || unavailableCount === 0" class="text-sm text-muted-foreground mb-4">
      {{ downloadCount > 0
        ? $t('courses.enrollPlugins.bodyDownload', { count: downloadCount }, downloadCount)
        : needsSetup
          ? $t('courses.enrollPlugins.bodySetup')
          : $t('courses.enrollPlugins.bodyReady') }}
    </p>

    <ul class="flex flex-col gap-2">
      <li
        v-for="p in plugins"
        :key="p.plugin_id"
        class="flex items-center gap-3 rounded-lg border border-border p-3"
        :data-plugin="p.plugin_id"
      >
        <svg class="w-5 h-5 shrink-0 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.6" aria-hidden="true">
          <path stroke-linecap="round" stroke-linejoin="round" d="M11 4a2 2 0 114 0v1a1 1 0 001 1h3a1 1 0 011 1v3a1 1 0 01-1 1h-1a2 2 0 100 4h1a1 1 0 011 1v3a1 1 0 01-1 1h-3a1 1 0 01-1-1v-1a2 2 0 10-4 0v1a1 1 0 01-1 1H6a1 1 0 01-1-1v-3a1 1 0 011-1h1a2 2 0 100-4H6a1 1 0 01-1-1V8a1 1 0 011-1h3a1 1 0 001-1V4z" />
        </svg>

        <div class="min-w-0 flex-1">
          <div class="text-sm font-medium truncate">{{ p.name }}</div>
        </div>

        <!-- Status pill -->
        <span
          v-if="statusOf(p) === 'onDevice'"
          class="badge-success text-xs px-2 py-0.5 rounded-full whitespace-nowrap"
        >{{ $t('courses.enrollPlugins.status.onDevice') }}</span>
        <span
          v-else-if="statusOf(p) === 'installing'"
          class="inline-flex items-center gap-1.5 text-xs text-muted-foreground whitespace-nowrap"
        >
          <AppSpinner size="xs" />
          {{ $t('courses.enrollPlugins.status.installing') }}
        </span>
        <span
          v-else-if="statusOf(p) === 'failed'"
          class="badge-error text-xs px-2 py-0.5 rounded-full whitespace-nowrap"
        >{{ $t('courses.enrollPlugins.status.failed') }}</span>
        <span
          v-else-if="statusOf(p) === 'unavailable'"
          class="badge-warning max-w-[55%] text-xs px-2 py-0.5 rounded-lg text-center"
        >{{ $t('courses.enrollPlugins.status.unavailable') }}</span>
        <span
          v-else-if="statusOf(p) === 'noDownload'"
          class="max-w-[55%] text-xs px-2 py-0.5 rounded-lg bg-muted text-center text-muted-foreground"
        >{{ $t('courses.enrollPlugins.status.noDownload') }}</span>
        <span
          v-else
          class="text-xs px-2 py-0.5 rounded-full bg-muted text-muted-foreground whitespace-nowrap tabular-nums"
        >{{ size(p.size_bytes) }}</span>
      </li>
    </ul>

    <div v-if="totalBytes > 0" class="mt-3 flex justify-between px-0.5 text-xs text-muted-foreground">
      <span>{{ $t('courses.enrollPlugins.total') }}</span>
      <span class="font-semibold text-foreground tabular-nums" data-testid="enroll-download-total">{{ size(totalBytes) }}</span>
    </div>

    <p v-if="unavailableCount > 0" class="alert alert-warning mt-3 text-xs" data-testid="enroll-unavailable-note">
      {{ $t('courses.enrollPlugins.unavailableNote', { count: unavailableCount }, unavailableCount) }}
    </p>

    <p v-if="wifiGate && !installing" class="alert alert-warning mt-3 text-xs" data-testid="enroll-wifi-note">
      {{ $t('courses.enrollPlugins.meteredNote') }}
    </p>

    <!-- Overall progress bar (only while installing) -->
    <div v-if="installing" class="mt-4">
      <div
        class="h-1.5 w-full rounded-full bg-muted/50 overflow-hidden"
        role="progressbar"
        :aria-label="$t('courses.enrollPlugins.progressLabel')"
        :aria-valuenow="progressPct"
        aria-valuemin="0"
        aria-valuemax="100"
      >
        <div
          class="h-full rounded-full bg-primary transition-all duration-(--duration-slow)"
          :style="{ width: `${progressPct}%` }"
          data-testid="enroll-progress"
        />
      </div>
    </div>

    <p v-if="error" role="alert" class="mt-3 text-sm badge-error px-3 py-2 rounded-md">
      {{ error }}
    </p>

    <template #footer>
      <div v-if="wifiGate" class="flex flex-wrap justify-end gap-2">
        <AppButton variant="outline" :loading="installing" data-testid="enroll-download-now" @click="emit('continue')">
          {{ unavailableCount > 0
            ? $t('courses.enrollPlugins.enrollAnywayDownloadNow')
            : $t('courses.enrollPlugins.downloadNow') }}
        </AppButton>
        <AppButton :disabled="installing" data-testid="enroll-on-wifi" @click="emit('defer')">
          {{ unavailableCount > 0
            ? $t('courses.enrollPlugins.enrollAnywayOnWifi')
            : $t('courses.enrollPlugins.enrollOnWifi') }}
        </AppButton>
      </div>
      <div v-else class="flex flex-wrap justify-end gap-2">
        <AppButton variant="ghost" :disabled="installing" @click="emit('cancel')">
          {{ $t('common.actions.cancel') }}
        </AppButton>
        <AppButton :loading="installing" data-testid="enroll-download" @click="emit('continue')">
          {{ error
            ? $t('common.actions.retry')
            : unavailableCount > 0
              ? $t('courses.enrollPlugins.enrollAnyway')
              : totalBytes > 0
                ? $t('courses.enrollPlugins.enrollAndDownload')
                : $t('courses.enrollPlugins.continue') }}
        </AppButton>
      </div>
    </template>
  </AppModal>
</template>
