<script setup lang="ts">
// The picture of the video being made, still or playing with its sound.
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import type { VideoPlan } from '@/media-studio/model'
import type { Clip } from '@/media-studio/encode'
import { drawAt } from '@/media-studio/draw'
import { playNarration } from '@/media-studio/playback'
import { HEIGHT, WIDTH } from '@/media-studio/stage'
import type { SceneTiming } from '@/media-studio/timing'

const props = defineProps<{
  plan: VideoPlan
  timings: readonly SceneTiming[]
  selected: number
  /** The sound of a scene, or nothing where it has none yet. */
  sound: (scene: number, signal: AbortSignal) => Promise<readonly Clip[]>
}>()
const emit = defineEmits<{ select: [scene: number]; failed: [error: unknown] }>()
const { t } = useI18n()

const canvas = useTemplateRef<HTMLCanvasElement>('canvas')
const time = ref(0)
const playing = ref(false)
const preparing = ref(false)
let context: AudioContext | undefined
let stopSound: (() => void) | undefined
let work: AbortController | undefined
let frame = 0

const caption = computed(() => props.timings[props.selected]?.captions.find(c => c.start <= time.value && time.value < c.end)?.text ?? '')

function draw() {
  const c = canvas.value?.getContext('2d')
  if (c) drawAt(c, props.plan, props.timings, time.value)
}
/** A still picture shows the scene once all of it is there. */
function rest() {
  const timing = props.timings[props.selected]
  if (timing) time.value = timing.start + Math.max(0, timing.duration - 0.4)
  draw()
}

function stop() {
  work?.abort(); work = undefined
  cancelAnimationFrame(frame)
  stopSound?.(); stopSound = undefined
  playing.value = false; preparing.value = false
  rest()
}

async function play(first: number, last: number) {
  stop()
  const mine = work = new AbortController()
  preparing.value = true
  // Made here, inside the click, or the browser keeps it silent.
  context ??= new AudioContext()
  void context.resume()
  const clips: (readonly Clip[])[] = props.plan.scenes.map(() => [])
  try {
    for (let i = first; i <= last; i++) {
      clips[i] = await props.sound(i, mine.signal)
      mine.signal.throwIfAborted()
    }
  }
  catch (error) {
    if (!mine.signal.aborted) { stop(); emit('failed', error) }
    return
  }
  preparing.value = false
  playing.value = true
  const from = props.timings[first]!.start
  const end = props.timings[last]!.start + props.timings[last]!.duration
  const sound = playNarration(context, clips, props.timings, from)
  stopSound = sound.stop
  const step = () => {
    time.value = Math.max(from, from + context!.currentTime - sound.began)
    if (time.value >= end) return stop()
    const scene = props.timings.findIndex(timing => time.value < timing.start + timing.duration)
    if (scene !== props.selected) emit('select', scene)
    draw()
    frame = requestAnimationFrame(step)
  }
  step()
}

onMounted(rest)
onBeforeUnmount(() => { stop(); void context?.close() })
watch(() => props.selected, () => { if (!playing.value) rest() })
// An edit while it plays would leave the sound and picture apart.
watch(() => props.plan, () => { if (playing.value) stop(); else rest() }, { deep: true, flush: 'post' })
watch(() => props.timings, () => { if (!playing.value) rest() }, { flush: 'post' })
defineExpose({ stop })
</script>

<template>
  <div>
    <div class="relative bg-black">
      <canvas ref="canvas" :width="WIDTH" :height="HEIGHT" class="block aspect-video w-full" role="img" :aria-label="plan.scenes[selected]?.title" data-video-stage />
      <p v-if="playing && caption" class="pointer-events-none absolute inset-x-3 bottom-3 text-center" :lang="plan.language" dir="auto"><span class="rounded bg-black/85 box-decoration-clone px-2 py-1 text-xs text-white sm:text-base">{{ caption }}</span></p>
    </div>
    <div class="flex flex-wrap items-center gap-2 border-b border-border p-3">
      <AppButton v-if="playing || preparing" type="button" size="sm" variant="secondary" @click="stop">{{ t('instructor.studio.video.stop') }}</AppButton>
      <template v-else>
        <AppButton type="button" size="sm" variant="secondary" @click="play(selected, selected)">{{ t('instructor.studio.video.playScene') }}</AppButton>
        <AppButton v-if="plan.scenes.length > 1" type="button" size="sm" variant="ghost" @click="play(0, plan.scenes.length - 1)">{{ t('instructor.studio.video.playAll') }}</AppButton>
      </template>
      <span class="text-xs text-muted-foreground" role="status">{{ preparing ? t('instructor.studio.video.makingVoice') : '' }}</span>
    </div>
  </div>
</template>
