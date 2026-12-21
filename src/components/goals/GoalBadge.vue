<script setup lang="ts">
import { computed, useId } from 'vue'
import { goalBadgeArtwork } from '@/utils/goalBadge'
import type { GoalBadgeChoice } from '@/types'

const props = defineProps<{ badge: GoalBadgeChoice }>()
const clipId = `goal-badge-${useId()}`
const art = computed(() => goalBadgeArtwork(props.badge))
</script>

<template>
  <svg viewBox="0 0 100 100" aria-hidden="true" focusable="false" :data-goal-badge="badge.family">
    <defs>
      <clipPath :id="clipId"><path :d="art.outline" /></clipPath>
    </defs>

    <g :clip-path="`url(#${clipId})`">
      <path :d="art.outline" :fill="art.palette.darkBase" />
      <template v-if="badge.family === 'shield'">
        <path d="M0 0H100V67H0Z" :fill="art.palette.mid1" />
        <circle v-bind="art.sun" :fill="art.palette.glow" />
        <path :d="`M 0 69 L ${art.peak.x} ${art.peak.y} L 55 54 L ${art.peak.other} 39 L 100 67 V 100 H 0 Z`" :fill="art.palette.darkBase" />
        <path :d="`M ${art.peak.x - 12} ${art.peak.y + 13} L ${art.peak.x} ${art.peak.y} L ${art.peak.x + 13} ${art.peak.y + 13} L ${art.peak.x} ${art.peak.y + 8} Z`" fill="#fff8e7" />
        <path :d="`M 0 66 Q 30 ${art.hill} 56 67 T 100 61 V 100 H 0 Z`" :fill="art.palette.mid2" />
        <path d="M 0 82 Q 48 66 74 82 T 100 79 V 100 H 0 Z" :fill="art.palette.darkBase" />
        <path
          v-for="tree in art.trees"
          :key="tree.x"
          d="M 0 -16 L 5 -8 H 3 L 8 0 H 2 V 4 H -2 V 0 H -8 L -3 -8 H -5 Z"
          :transform="`translate(${tree.x} ${tree.y}) scale(${tree.scale})`"
          :fill="art.palette.darkBase"
        />
      </template>
      <template v-else-if="badge.family === 'pennant'">
        <path
          v-for="(color, i) in [art.palette.mid1, art.palette.mid2, art.palette.glow, art.palette.mid1, art.palette.mid2]"
          :key="i"
          :d="`M 14 0 L 50 ${art.weave} L 86 0`"
          :transform="`translate(0 ${12 + i * 13})`"
          fill="none"
          :stroke="color"
          stroke-width="9"
        />
        <path d="M 27 11 V 85 M 73 11 V 85" fill="none" stroke="#fff8e7" stroke-dasharray="1 3" stroke-width="1.5" opacity=".7" />
        <path :d="`M 50 ${42 - art.diamond} L ${50 + art.diamond} 42 L 50 ${42 + art.diamond} L ${50 - art.diamond} 42 Z`" :fill="art.palette.glow" stroke="#202133" stroke-width="3" />
      </template>
      <template v-else>
        <path :d="art.outline" :fill="art.palette.mid2" transform="translate(8 8) scale(.84)" />
        <path :d="art.outline" :fill="art.palette.darkBase" transform="translate(12 12) scale(.76)" />
        <g v-for="([left, right], i) in art.rose" :key="i">
          <polygon :points="left" :fill="art.palette.glow" />
          <polygon :points="right" fill="#fff8e7" />
        </g>
      </template>
    </g>
    <path :d="art.outline" fill="none" stroke="#fff8e7" stroke-width="6" stroke-linejoin="round" />
    <path :d="art.outline" fill="none" stroke="#202133" stroke-width="3" stroke-linejoin="round" />
  </svg>
</template>
