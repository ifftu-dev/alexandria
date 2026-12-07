<script setup lang="ts">
import type { NotebookCover } from '@/types'
defineProps<{ cover?: NotebookCover }>()
</script>

<template>
  <span class="notebook-cover" :data-accent="cover?.accent_color ?? 'copper'" :data-pattern="cover?.chart_pattern ?? 'solid'" aria-hidden="true">
    <img v-if="cover?.cover_image" alt="" :src="cover.cover_image">
    <svg v-else viewBox="0 0 80 92" fill="none" stroke-linejoin="round" stroke-linecap="round">
      <g v-if="cover?.cover_preset === 'garden'" stroke="#334e35" stroke-width="2.5">
        <path d="M41 77V29m0 32Q17 60 14 40q22-3 27 21Zm0-16q2-24 24-27-1 22-24 27Z" fill="#bbd780"/>
        <path d="M27 68h30l-6 14H33Z" fill="#d48458"/>
      </g>
      <g v-else-if="cover?.cover_preset === 'stars'">
        <path d="M14 62 35 38l22 8 8-25" stroke="#ddd0a1" stroke-width="2"/>
        <path v-for="(star, i) in [[14,62],[35,38],[57,46],[65,21]]" :key="i" :transform="`translate(${star[0]} ${star[1]})`" d="m0-7 2 5 5 2-5 2-2 5-2-5-5-2 5-2Z" fill="#fff1b8"/>
      </g>
      <g v-else>
        <path d="m13 22 19 13h20l17-15-5 33-23 24-25-24Z" fill="#ed9965" stroke="#563828" stroke-width="2"/>
        <path d="m16 48 25 9 24-10-24 30Z" fill="#ffdfaf"/>
        <path d="m22 31 6 7-7-2Zm38 1-6 7 8-4Z" fill="#813b32"/>
        <path d="m27 50 4 2m19 0 5-3" stroke="#402e28" stroke-width="3"/>
        <path d="M37 60h9l-5 5Z" fill="#402e28"/>
      </g>
    </svg>
    <span class="notebook-pattern cover-ribbon" />
  </span>
</template>

<style scoped>
.notebook-cover { display: inline-flex; flex: none; width: 4.5rem; aspect-ratio: 4 / 5; overflow: hidden; position: relative; background: var(--notebook-accent); border: 1px solid currentColor; border-inline-start-width: 5px; border-radius: .2rem .65rem .65rem .2rem; box-shadow: 2px 2px 0 var(--app-border); }
.notebook-cover img, .notebook-cover svg { width: 100%; height: 100%; object-fit: cover; }
.cover-ribbon { position: absolute; inset-inline-end: .4rem; top: 0; width: .55rem; height: 1.65rem; border: 1px solid var(--app-foreground); clip-path: polygon(0 0,100% 0,100% 100%,50% 80%,0 100%); }
</style>
