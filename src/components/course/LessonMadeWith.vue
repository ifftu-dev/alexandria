<script setup lang="ts">
// What AI did in a lesson, above the lesson so it is read first.
import type { MadeWith } from '@/types'
defineProps<{ credit: MadeWith[] }>()
</script>
<template>
  <details class="group shrink-0 border-b border-border/60 px-4 md:px-6" data-testid="lesson-made-with">
    <summary class="flex min-h-11 w-fit cursor-pointer items-center gap-1.5 text-xs text-muted-foreground hover:text-foreground md:min-h-9">
      {{ $t('credits.ai.label') }}
      <svg class="h-3.5 w-3.5 transition-transform group-open:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" /></svg>
    </summary>
    <ul class="max-h-40 space-y-1 overflow-y-auto pb-2 text-xs">
      <li v-for="entry in credit" :key="`${entry.part}/${entry.model}`" class="break-words">
        {{ $t('credits.ai.line', { part: $t(`credits.ai.part.${entry.part}`), by: $t(`credits.ai.by.${entry.by}`), model: entry.model }) }}
      </li>
    </ul>
    <p class="pb-3 text-xs text-muted-foreground">{{ $t('credits.ai.reviewed') }}</p>
  </details>
</template>
