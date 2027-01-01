<script setup lang="ts">
/**
 * What a video lesson shows in place of its video while the clip is not on
 * this device yet: downloading, needing a connection, or short of space.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import PluginProgressCard from '@/components/plugin/PluginProgressCard.vue'
import { formatDownloadSize } from '@/composables/useNetwork'

export type VideoDownload =
  | { state: 'downloading'; done: number; total: number }
  | { state: 'connection' }
  | { state: 'space'; needed: number }

const props = defineProps<{ download: VideoDownload }>()
const emit = defineEmits<{ retry: [] }>()

const { t, locale } = useI18n()

const progress = computed(() => {
  if (props.download.state !== 'downloading') return null
  const { done, total } = props.download
  return {
    detail: t('plugins.host.download.progress', {
      done: formatDownloadSize(done, locale.value),
      total: formatDownloadSize(total, locale.value),
    }),
    fraction: total > 0 ? done / total : 0,
  }
})
</script>

<template>
  <div
    class="flex min-h-[220px] flex-1 items-center justify-center bg-card p-4"
    :data-video-download="download.state"
  >
    <PluginProgressCard
      v-if="progress"
      :title="$t('courses.video.download.downloading')"
      :detail="progress.detail"
      :fraction="progress.fraction"
    />
    <div v-else class="flex max-w-xs flex-col items-center gap-2 text-center" role="status">
      <template v-if="download.state === 'connection'">
        <p class="text-sm font-semibold text-foreground">{{ $t('courses.video.download.connectionTitle') }}</p>
        <p class="text-xs text-muted-foreground">{{ $t('courses.video.download.connectionBody') }}</p>
      </template>
      <template v-else-if="download.state === 'space'">
        <p class="text-sm font-semibold text-foreground">{{ $t('courses.video.download.spaceTitle') }}</p>
        <p class="text-xs text-muted-foreground">
          {{ $t('courses.video.download.spaceBody', { needed: formatDownloadSize(download.needed, locale) }) }}
        </p>
      </template>
      <AppButton size="sm" variant="outline" class="mt-1" data-testid="video-download-retry" @click="emit('retry')">
        {{ $t('plugins.host.download.tryAgain') }}
      </AppButton>
    </div>
  </div>
</template>
