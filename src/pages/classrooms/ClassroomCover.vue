<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{ room: string }>()
const seed = computed(() => Array.from(props.room).reduce((n, c) => (31 * n + c.charCodeAt(0)) >>> 0, 0))
const palette = computed(() => ['#414692', '#24605f', '#804d67', '#345d88', '#795138', '#574581'][seed.value % 6])
const motif = computed(() => seed.value % 5)
const sun = computed(() => 225 + seed.value % 115)
</script>

<template>
  <svg aria-hidden="true" viewBox="0 0 400 106" preserveAspectRatio="xMidYMid slice" class="w-full block" :style="{ background: palette }">
    <g v-if="motif === 0" fill="none" stroke="#fff">
      <ellipse v-for="i in 9" :key="i" cx="200" cy="53" :rx="48+i*15" ry="46" :transform="'rotate('+(i*7-38)+' 200 53)'" stroke-opacity=".42"/>
      <circle cx="200" cy="53" r="19" fill="#ffe3ac" stroke="none"/>
      <circle cx="96" cy="36" r="7" fill="#d9e5ff"/><circle cx="300" cy="70" r="5" fill="#fff"/>
    </g>
    <g v-else-if="motif === 1">
      <path v-for="i in 18" :key="i" :transform="'translate(0 '+(i*6-60)+')'" d="M-10 50Q70 -15 146 48T290 50T420 45" fill="none" stroke="white" :stroke-opacity=".15+i*.023" stroke-width="1.6"/>
      <circle cx="285" cy="43" r="26" fill="#ffe3ac"/>
    </g>
    <g v-else-if="motif === 2">
      <g v-for="i in 10" :key="i" :transform="'translate('+(i*42-34)+' 53)'">
        <rect x="-16" :y="-14-i%4*9" width="32" :height="28+i%4*18" rx="16" :fill="i===6?'#ffe3ac':'white'" :opacity="i===6?1:.12+i%4*.13"/>
      </g>
    </g>
    <g v-else-if="motif === 4">
      <g v-for="i in 8" :key="i" :transform="'translate('+(i*56-48)+' 53) rotate(45)'">
        <rect x="-25" y="-25" width="50" height="50" fill="none" stroke="white" stroke-opacity=".5"/>
        <circle r="15" :fill="i===3?'#ffe3ac':'#ffffff45'"/>
      </g>
    </g>
    <g v-else>
      <circle v-for="r in [76,53,35]" :key="r" :cx="sun" cy="60" :r="r" fill="#fff" opacity=".082"/>
      <circle :cx="sun" cy="60" r="24" fill="#ffe3ac"/>
      <path v-if="seed % 2" d="M0 50 52 28 116 67 174 40 259 79 350 45 400 65V106H0Z" fill="white" opacity=".24"/>
      <path v-else d="M0 75Q70 16 156 63T310 62T420 39V106H0Z" fill="white" opacity=".23"/>
      <path d="M0 63 Q75 105 160 70 T300 78 T410 51V106H0Z" fill="#111827" opacity=".43"/>
      <path d="M0 91 Q70 56 154 88 T320 86 T410 80V106H0Z" fill="#101729" opacity=".61"/>
      <g :transform="'translate(' + (seed % 42) + ' 0)'">
        <path d="M12 36 56 14 98 39 146 22 179 37 M56 14 66 55 98 39" fill="none" stroke="white" opacity=".37"/>
        <circle v-for="([x,y],i) in [[12,36],[56,14],[98,39],[146,22],[179,37],[66,55]]" :key="i" :cx="x" :cy="y" :r="i%2 ? 3.3 : 2" fill="#fff" opacity=".86"/>
      </g>
    </g>
  </svg>
</template>
