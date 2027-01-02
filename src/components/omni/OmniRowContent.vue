<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import CourseThumb from '@/components/course/CourseThumb.vue'
import PresenceDot from '@/components/ui/PresenceDot.vue'
import type { PaletteRow } from '@/composables/useOmniSearch'
import { usePresence } from '@/composables/usePresence'

const props = defineProps<{ item: PaletteRow }>()
const { t } = useI18n()
const { presenceFor } = usePresence()
// A course result's subtitle names its team; the lead's dot leads it.
const dot = computed(() => props.item.person_did ? presenceFor(props.item.person_did, 'search') : null)

const SYMBOLS: Partial<Record<PaletteRow['type'], string>> = {
  search: 'M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z',
  skill: 'M9.663 17h4.673M12 3v1m6.364 1.636l-.707.707M21 12h-1M4 12H3m3.343-5.657l-.707-.707m2.828 9.9a5 5 0 117.072 0l-.548.547A3.374 3.374 0 0014 18.469V19a2 2 0 11-4 0v-.531c0-.895-.356-1.754-.988-2.386l-.548-.547z',
  course: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
  classroom: 'M17 20h5v-2a4 4 0 00-3-3.87M9 20H4v-2a3 3 0 015.356-1.857M17 10.5a4 4 0 10-8 0 4 4 0 008 0z',
  lesson: 'M9 5v14l11-7z',
  note: 'M6 4h9l4 4v12H6zM9 11h7M9 15h5',
  person: 'M4 20a8 8 0 0116 0M16 8a4 4 0 11-8 0 4 4 0 018 0',
}
const GOALS = 'M21 12a9 9 0 11-18 0 9 9 0 0118 0zM16 12a4 4 0 11-8 0 4 4 0 018 0z'
const symbol = computed(() => props.item.symbol === ''
  ? GOALS
  : props.item.symbol ?? SYMBOLS[props.item.type === 'catalog' ? 'course' : props.item.type])
/** What kind of place this is; searches and commands speak for themselves. */
const kind = computed(() => {
  const { type } = props.item
  return type === 'search' || type === 'command' || type === 'choice' ? '' : t(`omni.type.${type}`)
})
</script>

<template>
  <CourseThumb v-if="item.cover" :course="item.cover" rounded="sm" class="omni-cover" />
  <span v-else-if="item.icon" class="omni-symbol omni-symbol--place text-base" aria-hidden="true">{{ item.icon }}</span>
  <span v-else class="omni-symbol" :class="{ 'omni-symbol--place': kind }" aria-hidden="true">
    <svg fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8">
      <path stroke-linecap="round" stroke-linejoin="round" :d="symbol" />
    </svg>
  </span>
  <span class="flex-1 min-w-0">
    <span dir="auto" class="block w-fit max-w-full truncate text-sm font-medium">{{ item.title }}</span>
    <span v-if="item.type !== 'command' && (kind || item.subtitle)" class="flex min-w-0 items-center gap-1.5 text-xs text-muted-foreground">
      <span v-if="kind" class="shrink-0">{{ kind }}</span>
      <span v-if="kind && item.subtitle" aria-hidden="true">·</span>
      <PresenceDot v-if="dot" :state="dot" size="xs" inline />
      <span v-if="item.subtitle" dir="auto" class="truncate">{{ item.subtitle }}</span>
    </span>
  </span>
</template>

<style scoped>
.omni-cover { width: 2.5rem; }
.omni-symbol {
  display: grid;
  flex: none;
  place-items: center;
  width: 1.75rem;
  color: var(--app-muted-foreground);
}
.omni-symbol svg { width: 1.125rem; height: 1.125rem; }
/* As wide as a cover, so that titles line up. */
.omni-symbol--place { width: 2.5rem; }
</style>
