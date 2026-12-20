<script setup lang="ts">
import { computed } from 'vue'
import type { PaletteRow } from '@/composables/useOmniSearch'
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'

const props = defineProps<{ item: PaletteRow }>()
const { presenceFor } = usePresence()
// A course result's subtitle names its team; the lead's dot leads it.
const dot = computed(() => (props.item.type === 'search' ? null : presenceFor(props.item.person_did, 'search')))
</script>

<template>
  <span v-if="item.icon" class="text-base flex-shrink-0" aria-hidden="true">{{ item.icon }}</span>
  <span v-else class="w-4 h-4 flex-shrink-0 text-muted-foreground" aria-hidden="true">
    <svg v-if="item.type === 'search'" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
      <path stroke-linecap="round" stroke-linejoin="round" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z" />
    </svg>
    <svg v-else-if="item.type === 'skill'" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
      <path stroke-linecap="round" stroke-linejoin="round" d="M9.663 17h4.673M12 3v1m6.364 1.636l-.707.707M21 12h-1M4 12H3m3.343-5.657l-.707-.707m2.828 9.9a5 5 0 117.072 0l-.548.547A3.374 3.374 0 0014 18.469V19a2 2 0 11-4 0v-.531c0-.895-.356-1.754-.988-2.386l-.548-.547z" />
    </svg>
    <svg v-else-if="item.type === 'course' || item.type === 'catalog'" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
      <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253" />
    </svg>
    <svg v-else-if="item.type === 'classroom'" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
      <path stroke-linecap="round" stroke-linejoin="round" d="M17 20h5v-2a4 4 0 00-3-3.87M9 20H4v-2a3 3 0 015.356-1.857M17 10.5a4 4 0 10-8 0 4 4 0 008 0z" />
    </svg>
  </span>
  <span class="flex-1 min-w-0">
    <span dir="auto" class="block text-sm truncate">{{ item.title }}</span>
    <span v-if="item.subtitle" dir="auto" class="flex items-center gap-1.5 text-xs text-muted-foreground min-w-0"><PresenceDot v-if="dot" :state="dot" size="xs" inline /><span class="truncate">{{ item.subtitle }}</span></span>
  </span>
</template>
