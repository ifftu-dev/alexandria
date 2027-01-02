<script setup lang="ts">
// Studio's voice download, where a video needs it and in Settings.
import { computed, onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { useStudioVoice } from '@/composables/useStudioVoice'

const { t } = useI18n()
const { status, received, askMetered, error, refresh, install, cancel, remove } = useStudioVoice()
onMounted(() => { if (!status.value) refresh().catch(() => {}) })
const megabytes = (bytes: number) => t('instructor.studio.video.voice.megabytes', { size: Math.round(bytes / 1_000_000) })
const share = computed(() => Math.min(1, received.value / (status.value?.size_bytes || 1)))
</script>

<template>
  <div v-if="status?.offered" class="space-y-2 rounded-lg border border-border p-3 text-sm" data-voice-download>
    <template v-if="status.state === 'downloading'">
      <p role="status">{{ t('instructor.studio.video.voice.downloading') }} · {{ megabytes(received) }} / {{ megabytes(status.size_bytes) }}</p>
      <progress class="w-full accent-primary" :value="share" :aria-label="t('instructor.studio.video.voice.downloading')" />
      <AppButton type="button" size="sm" variant="ghost" @click="cancel()">{{ t('common.actions.cancel') }}</AppButton>
    </template>
    <div v-else-if="status.state === 'ready'" class="flex flex-wrap items-center justify-between gap-2">
      <span>{{ megabytes(status.size_bytes) }} · {{ t('speech.packs.installed') }}</span>
      <AppButton type="button" size="sm" variant="outline" @click="remove()">{{ t('speech.packs.remove') }}</AppButton>
    </div>
    <template v-else>
      <p>{{ t('instructor.studio.video.voice.need', { size: megabytes(status.size_bytes) }) }}</p>
      <p v-if="askMetered" class="text-warning-text">{{ t('instructor.studio.video.voice.metered') }}</p>
      <p v-if="error" class="text-error" role="alert">{{ t('instructor.studio.video.voice.failed') }}</p>
      <AppButton type="button" size="sm" @click="install(askMetered)">{{ t(askMetered ? 'instructor.studio.video.voice.downloadAnyway' : 'instructor.studio.video.voice.download') }}</AppButton>
    </template>
  </div>
</template>
