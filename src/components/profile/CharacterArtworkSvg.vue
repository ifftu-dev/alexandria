<script setup lang="ts">
// Draws a character avatar. Paired features are drawn once and mirrored.
import { computed } from 'vue'

import { COATS, CREATURES, SKIES, TOUCHES, type Character } from '@/utils/characterAvatar'

const props = defineProps<{ character: Character }>()

const INK = '#27243c'
const CREAM = '#fff3d9'
const PINK = '#ff9a89'
const JACKETS = ['#3e409a', '#327969', '#b54349', '#416399'] as const
const SIDES = [undefined, 'translate(120) scale(-1 1)'] as const

const creature = computed(() => CREATURES[props.character.creature])
const coat = computed(() => COATS[props.character.coat]?.color)
const sky = computed(() => SKIES[props.character.sky]?.color)
const touch = computed(() => TOUCHES[props.character.touch])
const jacket = computed(() => JACKETS[props.character.sky % JACKETS.length])
const scarf = computed(() => props.character.sky === 0 ? '#ed7448' : '#ffcb5b')
/** Frogs' eyes sit on top of the head. */
const eyeY = computed(() => creature.value === 'frog' ? 46 : 60)
</script>

<template>
  <svg viewBox="0 0 120 120" class="block h-full w-full" fill="none" stroke-linecap="round" aria-hidden="true">
    <rect width="120" height="120" :fill="sky" />
    <path d="M21 120Q24 82 60 82Q96 82 99 120Z" :fill="jacket" />

    <g v-for="(side, i) in SIDES" :key="`ear-${i}`" :transform="side">
      <template v-if="creature === 'fox' || creature === 'owl' || creature === 'cat'">
        <path d="M24 53Q15 7 26 16L54 35Z" :fill="coat" />
        <path d="M28 41L25 23 43 37Z" :fill="creature === 'owl' ? INK : PINK" />
      </template>
      <template v-else-if="creature === 'rabbit'">
        <ellipse cx="43" cy="29" rx="11" ry="26" transform="rotate(-12 43 29)" :fill="coat" />
        <ellipse cx="43" cy="28" rx="5" ry="19" transform="rotate(-12 43 29)" :fill="PINK" />
      </template>
      <circle v-else-if="creature === 'frog'" cx="38" cy="43" r="19" :fill="coat" />
      <template v-else-if="creature === 'otter'">
        <circle cx="27" cy="46" r="10" :fill="coat" />
        <circle cx="27" cy="46" r="5" :fill="PINK" />
      </template>
      <template v-else>
        <circle cx="32" cy="40" r="15" :fill="creature === 'panda' ? INK : coat" />
        <circle cx="32" cy="40" r="8" :fill="creature === 'panda' ? INK : PINK" />
      </template>
    </g>

    <path d="M20 64Q20 30 60 30Q100 30 100 64Q107 95 60 95Q13 95 20 64Z" :fill="coat" />
    <path v-if="creature === 'cat'" d="M46 32l6 11 3-13 6 16 4-16 4 13 5-11Q60 28 46 32" fill="#ab5838" />

    <g v-for="(side, i) in SIDES" :key="`face-${i}`" :transform="side">
      <path v-if="creature === 'fox'" d="M19 68Q38 58 60 78V95Q23 94 19 68Z" :fill="CREAM" />
      <circle v-else-if="creature === 'owl'" cx="43" cy="60" r="20" :fill="CREAM" />
      <circle v-else-if="creature === 'frog'" cx="39" cy="46" r="12" :fill="CREAM" />
      <path v-else-if="creature === 'cat'" d="M30 74L14 70M30 78L14 81" :stroke="INK" stroke-width="1.6" />
      <ellipse v-else-if="creature === 'panda'" cx="40" cy="60" rx="12" ry="15" transform="rotate(26 40 60)" :fill="INK" />
      <circle v-else-if="creature === 'bear'" cx="53" cy="75" r="12" :fill="CREAM" />
      <template v-else-if="creature === 'otter'">
        <ellipse cx="50" cy="79" rx="19" ry="13" :fill="CREAM" />
        <path d="M37 78L22 75M37 82L23 85" :stroke="INK" stroke-width="1.6" />
      </template>

      <circle cx="40" :cy="eyeY" :r="creature === 'owl' ? 9 : 5.5" :fill="creature === 'panda' ? CREAM : INK" />
      <circle cx="41" :cy="eyeY - 2" r="1.7" :fill="creature === 'panda' ? INK : 'white'" />
      <ellipse cx="32" :cy="creature === 'frog' ? 62 : 71" rx="6" ry="3" :fill="PINK" opacity="0.82" />
    </g>

    <path v-if="creature === 'owl'" d="M53 68L67 68 60 78Z" fill="#eb8d29" />
    <path v-else-if="creature === 'frog'" d="M45 65Q60 79 75 65" :stroke="INK" stroke-width="2.5" />
    <template v-else>
      <path d="M54 71Q60 68 66 71Q60 81 54 71" :fill="INK" />
      <path d="M60 75Q54 82 50 77M60 75Q66 82 70 77" :stroke="INK" stroke-width="1.8" />
    </template>

    <g v-if="touch === 'glasses'" :stroke="INK" stroke-width="2.5">
      <circle cx="40" :cy="eyeY" r="15" />
      <circle cx="80" :cy="eyeY" r="15" />
      <path :d="`M55 ${eyeY}q5-5 10 0`" />
    </g>
    <template v-else-if="touch === 'sprout'">
      <path d="M60 34Q60 24 61 18" stroke="#287258" stroke-width="3" />
      <path d="M60 24Q40 24 43 10Q59 8 60 24M61 20Q63 4 78 7Q79 20 61 20" fill="#298562" />
    </template>
    <template v-else-if="touch === 'beret'">
      <path d="M32 34Q29 14 66 15Q92 17 92 32L86 39Z" fill="#c43e54" />
      <path d="M62 16L65 10" stroke="#982740" stroke-width="5" />
    </template>
    <template v-else-if="touch === 'explorer'">
      <path d="M32 35L38 17Q62 8 82 17L88 35Z" fill="#edb857" />
      <path d="M33 30H87" stroke="#b66c3e" stroke-width="6" />
      <path d="M20 36H100" stroke="#fed482" stroke-width="7" />
    </template>

    <path d="M33 89Q60 98 87 89Q91 98 79 101L87 116H72L68 102Q31 102 33 89" :fill="scarf" />
    <path d="M75 108H82" stroke="#c26942" stroke-width="2" />
  </svg>
</template>
