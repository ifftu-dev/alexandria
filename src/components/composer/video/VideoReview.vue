<script setup lang="ts">
// The finished file, watched to its end before it may be kept.
import { computed, onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import type { CreditText } from '@/media-studio/endcard'
import type { SceneTiming } from '@/media-studio/timing'

const props = defineProps<{ bytes: Uint8Array<ArrayBuffer>; timings: readonly SceneTiming[]; credit: CreditText; language: string; replaces: boolean; keeping: boolean; error: string }>()
const emit = defineEmits<{ keep: []; edit: [] }>()
const { t } = useI18n()

const url = URL.createObjectURL(new Blob([props.bytes], { type: 'video/mp4' }))
onBeforeUnmount(() => URL.revokeObjectURL(url))

const now = ref(0)
/** How far it has played without a jump ahead. */
const reached = ref(0)
const watched = ref(false)
const checked = ref(false)
const captions = computed(() => props.timings.flatMap(timing => timing.captions))
const caption = computed(() => captions.value.find(c => c.start <= now.value && now.value < c.end)?.text ?? '')

function tick(event: Event) {
  const video = event.target as HTMLVideoElement
  now.value = video.currentTime
  if (!video.seeking && video.currentTime <= reached.value + 2 * video.playbackRate) reached.value = Math.max(reached.value, video.currentTime)
  if (reached.value >= video.duration - 0.5) watched.value = true
}
function hold(event: Event) {
  const video = event.target as HTMLVideoElement
  if (!watched.value && video.currentTime > reached.value + 1) video.currentTime = reached.value
}
</script>

<template>
  <div class="grid items-start gap-4 lg:grid-cols-[minmax(0,1.65fr)_minmax(320px,1fr)]" data-video-review>
    <section class="overflow-hidden rounded-xl border border-border bg-card">
      <div class="relative bg-black">
        <video :src="url" controls playsinline class="block aspect-video w-full" @timeupdate="tick" @ended="tick" @seeked="hold" />
        <p v-if="caption" class="pointer-events-none absolute inset-x-3 top-3 text-center" :lang="language" dir="auto"><span class="rounded bg-black/85 box-decoration-clone px-2 py-1 text-xs text-white sm:text-base">{{ caption }}</span></p>
      </div>
      <dl class="space-y-1 p-4 text-sm" data-video-credit :lang="language" dir="auto">
        <div v-for="line in credit.lines" :key="line.label" class="flex gap-2"><dt class="w-24 shrink-0 text-muted-foreground">{{ line.label }}</dt><dd>{{ line.value }}</dd></div>
      </dl>
    </section>
    <aside class="space-y-4 rounded-xl border border-border bg-card p-4">
      <h3 class="font-semibold">{{ t('instructor.studio.video.transcript') }}</h3>
      <ol class="max-h-72 space-y-1 overflow-y-auto text-sm" tabindex="0" :aria-label="t('instructor.studio.video.transcript')" :lang="language" dir="auto"><li v-for="line in captions" :key="line.start" class="rounded px-2 py-1" :class="line.start <= now && now < line.end ? 'bg-primary/10 text-primary-text' : ''">{{ line.text }}</li></ol>
      <p v-if="replaces" class="text-sm">{{ t('instructor.studio.video.replaceHelp') }}</p>
      <p v-if="!watched" class="text-sm text-muted-foreground">{{ t('instructor.studio.video.watchFirst') }}</p>
      <label class="flex items-start gap-2 text-sm"><input v-model="checked" type="checkbox" class="mt-1 accent-primary" :disabled="!watched">{{ t('instructor.studio.video.checked') }}</label>
      <p v-if="error" class="text-sm text-error" role="alert">{{ error }}</p>
      <div class="flex flex-wrap gap-2">
        <AppButton type="button" :disabled="!checked" :loading="keeping" @click="emit('keep')">{{ t(replaces ? 'instructor.studio.video.replace' : 'instructor.studio.video.keep') }}</AppButton>
        <AppButton type="button" variant="ghost" :disabled="keeping" @click="emit('edit')">{{ t('instructor.studio.video.backToScenes') }}</AppButton>
      </div>
    </aside>
  </div>
</template>
