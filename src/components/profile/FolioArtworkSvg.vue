<script setup lang="ts">
import { computed } from 'vue'

import { buildFolioArtwork, type FolioAspect } from '@/utils/profileAvatar'

let uidCounter = 0

interface Props {
  seed: string
  aspect?: FolioAspect
  grain?: boolean
}

const props = withDefaults(defineProps<Props>(), {
  aspect: 'square',
  grain: true,
})

const uid = `pf-${++uidCounter}`
const art = computed(() => buildFolioArtwork(props.seed, props.aspect))
const transformAttr = computed(() =>
  art.value.rotation ? `rotate(${art.value.rotation} ${art.value.cx} ${art.value.cy})` : undefined,
)
</script>

<template>
  <svg
    :viewBox="`0 0 ${art.width} ${art.height}`"
    preserveAspectRatio="xMidYMid slice"
    class="block h-full w-full"
    aria-hidden="true"
  >
    <defs>
      <filter v-if="grain" :id="`g-${uid}`" x="0%" y="0%" width="100%" height="100%">
        <feTurbulence type="fractalNoise" baseFrequency="1.45" numOctaves="2" stitchTiles="stitch" result="n" />
        <feColorMatrix type="saturate" values="0" in="n" result="gn" />
        <feComponentTransfer in="gn" result="a">
          <feFuncA type="linear" slope="0.14" />
        </feComponentTransfer>
        <feBlend mode="soft-light" in="SourceGraphic" in2="a" />
      </filter>
      <linearGradient :id="`sh-${uid}`" x1="0" y1="0" x2="1" y2="1">
        <stop offset="0%" stop-color="#ffffff" stop-opacity="0.22" />
        <stop offset="55%" stop-color="#ffffff" stop-opacity="0" />
        <stop offset="100%" stop-color="#000000" stop-opacity="0.18" />
      </linearGradient>
    </defs>

    <g :filter="grain ? `url(#g-${uid})` : undefined">
      <rect :width="art.width" :height="art.height" :fill="art.background" />
      <g :transform="transformAttr">
        <template v-for="(s, idx) in art.shapes" :key="idx">
          <rect
            v-if="s.kind === 'rect'"
            :x="s.x"
            :y="s.y"
            :width="s.width"
            :height="s.height"
            :rx="s.rx"
            :fill="s.fill"
            :fill-opacity="s.opacity"
          />
          <circle
            v-else-if="s.kind === 'circle'"
            :cx="s.cx"
            :cy="s.cy"
            :r="s.r"
            :fill="s.fill ?? 'none'"
            :fill-opacity="s.opacity"
            :stroke="s.stroke"
            :stroke-width="s.strokeWidth"
            :stroke-opacity="s.strokeOpacity"
          />
          <path
            v-else-if="s.kind === 'path'"
            :d="s.d"
            :fill="s.fill ?? 'none'"
            :fill-opacity="s.opacity"
            :stroke="s.stroke"
            :stroke-width="s.strokeWidth"
            :stroke-opacity="s.strokeOpacity"
          />
          <polygon
            v-else-if="s.kind === 'polygon'"
            :points="s.points"
            :fill="s.fill"
            :fill-opacity="s.opacity"
          />
          <line
            v-else-if="s.kind === 'line'"
            :x1="s.x1"
            :y1="s.y1"
            :x2="s.x2"
            :y2="s.y2"
            :stroke="s.stroke"
            :stroke-width="s.strokeWidth"
            :stroke-opacity="s.strokeOpacity"
          />
        </template>
      </g>
      <rect :width="art.width" :height="art.height" :fill="`url(#sh-${uid})`" />
    </g>
  </svg>
</template>
