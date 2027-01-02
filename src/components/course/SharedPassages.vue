<script setup lang="ts">
// Passages two lessons share, side by side, with what matches marked.
import type { SharedPassage } from '@/types'
defineProps<{ passages: SharedPassage[]; total: number; ours: string; theirs: string }>()
</script>

<template>
  <div v-for="(passage, index) in passages" :key="index" class="mt-3 grid gap-3 sm:grid-cols-2 sm:gap-4">
    <div v-for="side in (['ours', 'theirs'] as const)" :key="side" class="min-w-0">
      <p v-if="!index" class="mb-1 break-words text-xs font-medium text-muted-foreground">{{ side === 'ours' ? ours : theirs }}</p>
      <p class="break-words text-sm leading-6" dir="auto"><span class="text-muted-foreground">{{ passage[side].before }}</span><mark class="match">{{ passage[side].passage }}</mark><span class="text-muted-foreground">{{ passage[side].after }}</span></p>
    </div>
  </div>
  <p v-if="total > passages.length" class="mt-2 text-xs text-muted-foreground">{{ $t('credits.matches.morePassages', { count: total - passages.length }, total - passages.length) }}</p>
</template>

<style scoped>
.match {
  padding-block: 0.1em;
  border-radius: 3px;
  background: color-mix(in srgb, var(--app-primary) 20%, transparent);
  color: inherit;
  box-decoration-break: clone;
}
</style>
