<script setup lang="ts">
import { useId } from 'vue'
import WelcomeBooks from '@/components/guardian/WelcomeBooks.vue'

// Compact states (filters, errors and inline panels) opt out of the artwork.
const symbols = {
  goal: 'M21 12a9 9 0 1 1-9-9m5 9a5 5 0 1 1-5-5m0 5 6-6m-1 1V4l3-3v3h3l-3 3z',
  video: 'M4 5h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zm12 5 6-4v12l-6-4z',
  chat: 'M7 17 2 21V7a4 4 0 0 1 4-4h12a4 4 0 0 1 4 4v6a4 4 0 0 1-4 4H7zm0-9h10M7 12h6',
  inbox: 'M2 12 6 4h12l4 8v6a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zm0 0h6a4 4 0 0 0 8 0h6',
  award: 'M19 9a7 7 0 1 1-14 0 7 7 0 0 1 14 0zM8 15 6 22l6-3 6 3-2-7M9 9l2 2 4-4',
  network: 'M15 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0zM8 18a3 3 0 1 1-6 0 3 3 0 1 1 6 0zm14 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0zM6 15l4-7m4 0 4 7M8 18h8',
  calendar: 'M5 5h14a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM7 2v5m10-5v5M3 10h18M8 15l3 3 5-5',
  bell: 'M5 10a7 7 0 1 1 14 0q0 5 3 7H2q3-2 3-7zm5 10q2 3 4 0',
  search: 'M10.5 17a6.5 6.5 0 1 1 0-13 6.5 6.5 0 0 1 0 13zM21 21l-5.5-5.5M8 10.5h5',
  vote: 'M4 11h16v9H4zM8 11V4h8v7M10 7.5l1.5 1.5L14 6',
  tools: 'M4 4h6a3 3 0 1 1 6 0h4v6a3 3 0 1 1 0 6v4h-6a3 3 0 1 0-6 0H4v-6a3 3 0 1 0 0-6z',
}

defineProps<{
  title?: string
  description?: string
  icon?: string
  illustration?: 'books' | keyof typeof symbols
  compact?: boolean
}>()
const gradient = useId()
</script>

<template>
  <div class="text-center" :class="illustration ? 'welcome' : 'card p-8'">
    <WelcomeBooks v-if="illustration === 'books'" />
    <svg v-else-if="illustration" aria-hidden="true" viewBox="0 0 320 150" :class="compact ? 'max-w-44 sm:max-w-52' : 'max-w-60 sm:max-w-80'" class="mx-auto mb-4 w-full text-primary">
      <defs>
        <linearGradient :id="gradient" x2=".8" y2="1">
          <stop stop-color="#a194ff" /><stop offset="1" stop-color="#5240bf" />
        </linearGradient>
      </defs>
      <ellipse cx="160" cy="83" rx="129" ry="43" transform="rotate(-12 160 83)" fill="none" stroke="currentColor" stroke-dasharray="3 5" opacity=".5" />
      <g fill="currentColor">
        <path d="M48 33q2 11 11 12-9 1-11 12-2-11-11-12 9-1 11-12ZM274 87q2 8 9 10-7 1-9 10-2-9-9-10 7-2 9-10Z" />
        <circle cx="248" cy="22" r="3"/><circle cx="32" cy="100" r="2"/>
      </g>
      <g class="cards" stroke="white" stroke-opacity=".4">
        <g transform="rotate(-18 114 87)">
          <rect x="76" y="40" width="76" height="92" rx="14" fill="#11958d"/>
          <path d="M88 93q7-44 17-16t25-16M88 108h50m-50 8h20" fill="none" stroke-width="4" stroke-linecap="round"/>
        </g>
        <g transform="rotate(18 206 87)">
          <rect x="168" y="40" width="76" height="92" rx="14" fill="#d07644"/>
          <circle cx="219" cy="64" r="10" fill="#ffdb93"/>
          <path d="m181 106 20-34 13 18 9-9 12 25z" fill="#ffb974"/>
        </g>
        <rect x="114" y="13" width="92" height="112" rx="17" :fill="'url(#' + gradient + ')'"/>
        <path :d="symbols[illustration]" transform="translate(136 35) scale(2)" fill="none" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" stroke-opacity="1"/>
        <path d="M137 98h46m-35 9h24" stroke-width="4" stroke-linecap="round"/>
      </g>
    </svg>
    <div v-else-if="icon" class="mb-3 text-4xl leading-none opacity-80" aria-hidden="true">{{ icon }}</div>
    <p class="mb-1 text-foreground" :class="illustration ? (compact ? 'text-base font-semibold sm:text-lg' : 'text-xl font-bold sm:text-2xl') : 'text-sm font-medium'">{{ title || $t('common.empty.title') }}</p>
    <p v-if="description" class="text-muted-foreground" :class="illustration ? 'mx-auto mt-2 max-w-md text-sm leading-relaxed' : 'text-xs'">{{ description }}</p>
    <div v-if="$slots.action" :class="illustration ? 'mt-5 flex flex-wrap items-center justify-center gap-3' : 'mt-4'">
      <slot name="action" />
    </div>
  </div>
</template>

<style scoped>
.welcome {
  padding: clamp(1rem, 5vh, 4rem) .5rem;
  overflow-wrap: anywhere;
  background: radial-gradient(ellipse 48% 38% at 50% 32%, color-mix(in srgb, var(--app-primary) 11%, transparent), transparent);
}
.cards { filter: drop-shadow(0 6px 5px rgb(0 0 0 / .16)); }
</style>
