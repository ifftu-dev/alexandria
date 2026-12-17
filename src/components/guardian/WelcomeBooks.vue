<script setup lang="ts">
import NotebookCover from './NotebookCover.vue'
import type { NotebookCover as Cover } from '@/types'


const covers: Cover[] = [
  { cover_preset: 'garden', accent_color: 'teal', chart_pattern: 'striped', cover_image: null, cover_story: '' },
  { cover_preset: 'stars', accent_color: 'violet', chart_pattern: 'dotted', cover_image: null, cover_story: '' },
  { cover_preset: 'paper_fox', accent_color: 'copper', chart_pattern: 'solid', cover_image: null, cover_story: '' },
]
</script>

<template>
    <div aria-hidden="true" class="books">
      <svg viewBox="0 0 320 150" fill="currentColor" class="absolute inset-0 h-full w-full text-primary">
        <path d="M37 48q2 11 11 12-9 1-11 12-2-11-11-12 9-1 11-12ZM274 87q2 8 9 10-7 1-9 10-2-9-9-10 7-2 9-10Z" />
        <path opacity=".55" d="M255 14q2 9 9 10-7 1-9 10-2-9-9-10 7-1 9-10ZM62 103l4 5-4 5-4-5Z" />
        <circle cx="73" cy="26" r="3" /><circle cx="289" cy="55" r="2" />
      </svg>
      <NotebookCover v-for="cover in covers" :key="cover.cover_preset" :cover="cover" />
    </div>
</template>

<style scoped>
.books {
  position: relative;
  display: grid;
  place-items: center;
  width: min(100%, 20rem);
  aspect-ratio: 320/150;
  margin: 0 auto 1rem;
}

.books .notebook-cover {
  grid-area: 1 / 1;
  width: 26%;
  color: color-mix(in srgb, var(--notebook-accent), var(--app-foreground) 30%);
  box-shadow: inset 1px 0 0 color-mix(in srgb, white 30%, transparent), 0 4px 0 var(--app-card), 0 12px 18px color-mix(in srgb, black 18%, transparent);
}

.books .notebook-cover:first-of-type { transform: translate(-66%, 8%) rotate(-16deg); }
.books .notebook-cover:nth-of-type(2) { transform: translate(66%, 8%) rotate(16deg); }
.books .notebook-cover:last-of-type { transform: translateY(-6%); }

@media (max-width: 639px) { .books { max-width: 15rem; } }
</style>
