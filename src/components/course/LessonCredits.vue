<script setup lang="ts">
// The credits under a lesson in the player, closed until asked for.
import { creditLine } from '@/utils/credits'
import CreditTitle from './CreditTitle.vue'
import type { LessonSource } from '@/types'
defineProps<{ sources: LessonSource[] }>()
</script>
<template>
  <details class="shrink-0 border-t border-border/60 px-4 max-md:pb-20 md:px-6" data-lesson-credits>
    <summary class="flex min-h-11 cursor-pointer items-center text-xs text-muted-foreground hover:text-foreground md:min-h-9">{{ $t('credits.count', { count: sources.length }, sources.length) }}</summary>
    <ul class="max-h-40 space-y-2 overflow-y-auto pb-3">
      <li v-for="(source, i) in sources" :key="i">
        <p class="break-words text-xs font-medium"><CreditTitle :source="source" :title="source.title" /></p>
        <p class="break-words text-xs text-muted-foreground">{{ [creditLine(source, $t), $t(`credits.use.${source.use}`)].filter(Boolean).join(' · ') }}</p>
      </li>
    </ul>
  </details>
</template>
