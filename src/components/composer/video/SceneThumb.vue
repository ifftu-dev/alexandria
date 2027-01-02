<script setup lang="ts">
// One scene as it looks once everything in it has come on screen.
import { onMounted, useTemplateRef, watch } from 'vue'
import type { VideoPlan } from '@/media-studio/model'
import { drawScene } from '@/media-studio/draw'
import { HEIGHT, WIDTH } from '@/media-studio/stage'
import type { SceneTiming } from '@/media-studio/timing'

const props = defineProps<{ plan: VideoPlan; index: number; timing: SceneTiming }>()
const canvas = useTemplateRef<HTMLCanvasElement>('canvas')
const SHARE = 1 / 6

function draw() {
  const c = canvas.value?.getContext('2d')
  if (!c) return
  c.setTransform(SHARE, 0, 0, SHARE, 0, 0)
  drawScene(c, props.plan, props.index, props.timing, Math.max(0, props.timing.duration - 0.4))
}
onMounted(draw)
watch(() => [props.plan.scenes[props.index], props.plan.palette, props.plan.language, props.timing], draw, { deep: true, flush: 'post' })
</script>

<template>
  <canvas ref="canvas" :width="WIDTH * SHARE" :height="HEIGHT * SHARE" class="block aspect-video w-full" aria-hidden="true" />
</template>
