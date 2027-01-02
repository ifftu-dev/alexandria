<script setup lang="ts">
// The instructor's own voice for one scene: record, listen, redo, and move the
// points where one sentence ends and the next begins.
import { computed, onBeforeUnmount, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import type { Recording } from '@/media-studio/model'
import type { Clip } from '@/media-studio/encode'
import { decodeRecording, playNarration } from '@/media-studio/playback'

const props = defineProps<{
  sentences: readonly string[]
  recording?: Recording
  /** False when the words changed after the recording. */
  fits: boolean
  disabled: boolean
  language: string
  load: () => Promise<readonly Clip[]>
  store: (clip: Clip) => Promise<Recording>
}>()
const emit = defineEmits<{ change: [recording: Recording | undefined] }>()
const { t } = useI18n()

const state = ref<'idle' | 'recording' | 'working'>('idle')
const seconds = ref(0)
const error = ref('')
let recorder: MediaRecorder | undefined
let ticking: ReturnType<typeof setInterval> | undefined
let context: AudioContext | undefined
let silence: (() => void) | undefined
let gone = false

const inner = computed(() => props.recording?.cuts.slice(1, -1) ?? [])
const clock = computed(() => `${Math.floor(seconds.value / 60)}:${String(seconds.value % 60).padStart(2, '0')}`)

async function start() {
  error.value = ''
  silence?.()
  let stream: MediaStream
  try { stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1, echoCancellation: false } }) }
  catch { error.value = t('instructor.studio.video.record.noMicrophone'); return }
  // The scene was closed while the device asked for permission.
  if (gone) return stream.getTracks().forEach(track => track.stop())
  const parts: Blob[] = []
  recorder = new MediaRecorder(stream)
  recorder.ondataavailable = event => parts.push(event.data)
  recorder.onstop = async () => {
    stream.getTracks().forEach(track => track.stop())
    clearInterval(ticking)
    if (gone) return
    state.value = 'working'
    try { emit('change', await props.store(await decodeRecording(await new Blob(parts).arrayBuffer()))) }
    catch { error.value = t('instructor.studio.video.record.failed') }
    finally { state.value = 'idle' }
  }
  recorder.start()
  seconds.value = 0
  ticking = setInterval(() => { seconds.value++ }, 1000)
  state.value = 'recording'
}

async function listen(sentence?: number) {
  silence?.()
  context ??= new AudioContext()
  void context.resume()
  try {
    const clips = await props.load()
    const wanted = sentence === undefined ? clips : clips.slice(sentence, sentence + 1)
    let at = 0
    const cues = wanted.map((clip) => { const start = at; at += clip.samples.length / clip.sampleRate; return start })
    silence = playNarration(context, [wanted], [{ start: 0, cues }], 0).stop
  }
  catch { error.value = t('instructor.studio.video.record.failed') }
}

function move(index: number, value: string) {
  const { recording } = props
  if (!recording) return
  silence?.()
  emit('change', { ...recording, cuts: recording.cuts.map((cut, i) => (i === index + 1 ? Number(value) : cut)) })
}

onBeforeUnmount(() => {
  gone = true
  clearInterval(ticking)
  silence?.()
  if (recorder?.state === 'recording') recorder.stop()
  void context?.close()
})
</script>

<template>
  <div class="space-y-3" data-record-scene>
    <p v-if="recording && !fits" class="rounded-lg border border-warning/30 bg-warning/5 p-3 text-sm text-warning-text" role="status">{{ t('instructor.studio.video.record.stale') }}</p>
    <div class="flex flex-wrap items-center gap-2">
      <AppButton v-if="state === 'recording'" type="button" size="sm" variant="danger" @click="recorder?.stop()">{{ t('instructor.studio.video.record.stop') }} · {{ clock }}</AppButton>
      <AppButton v-else type="button" size="sm" variant="secondary" :disabled="disabled" :loading="state === 'working'" @click="start">{{ t(recording ? 'instructor.studio.video.record.again' : 'instructor.studio.video.record.start') }}</AppButton>
      <template v-if="recording && state === 'idle'">
        <AppButton v-if="fits" type="button" size="sm" variant="ghost" @click="listen()">{{ t('instructor.studio.video.listen') }}</AppButton>
        <AppButton type="button" size="sm" variant="ghost" :disabled="disabled" @click="emit('change', undefined)">{{ t('instructor.studio.video.record.remove') }}</AppButton>
      </template>
    </div>
    <p v-if="state === 'recording'" class="text-sm" :lang="language" dir="auto">{{ sentences.join(' ') }}</p>
    <p v-if="error" class="text-sm text-error" role="alert">{{ error }}</p>
    <details v-if="recording && fits && inner.length" class="text-sm">
      <summary class="cursor-pointer text-muted-foreground">{{ t('instructor.studio.video.record.cuts') }}</summary>
      <p class="mt-2 text-xs text-muted-foreground">{{ t('instructor.studio.video.record.cutsHelp') }}</p>
      <ol class="mt-2 space-y-3">
        <li v-for="(sentence, i) in sentences" :key="i" class="space-y-1">
          <div class="flex items-start justify-between gap-2"><span :lang="language" dir="auto">{{ sentence }}</span><AppButton type="button" size="xs" variant="ghost" :aria-label="t('instructor.studio.video.record.listenTo', { number: i + 1 })" @click="listen(i)">{{ t('instructor.studio.video.listen') }}</AppButton></div>
          <input v-if="i < inner.length" type="range" class="w-full accent-primary" step="0.02" :disabled="disabled" :min="recording.cuts[i]! + 0.1" :max="recording.cuts[i + 2]! - 0.1" :value="inner[i]" :aria-label="t('instructor.studio.video.record.cutAfter', { number: i + 1 })" @change="move(i, ($event.target as HTMLInputElement).value)">
        </li>
      </ol>
    </details>
  </div>
</template>
