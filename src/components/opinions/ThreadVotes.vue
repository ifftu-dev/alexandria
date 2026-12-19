<script setup lang="ts">
defineProps<{ score: number; vote: number; disabled?: boolean; vertical?: boolean }>()
defineEmits<{ vote: [value: number] }>()
</script>
<template>
  <div class="inline-flex shrink-0 items-center rounded-full text-xs" :class="[vertical ? 'flex-col rounded-xl py-1' : '', vote === 1 ? 'bg-primary/10' : vote === -1 ? 'bg-error/10' : 'bg-muted/60']">
    <button type="button" class="vote-button rounded-full hover:bg-primary/15 disabled:opacity-40" :class="vote === 1 ? 'text-primary' : 'text-muted-foreground'" :aria-label="$t('opinions.threads.upvote')" :aria-pressed="vote === 1" :disabled="disabled" @click.prevent="$emit('vote', vote === 1 ? 0 : 1)">
      <svg viewBox="0 0 24 24" :fill="vote === 1 ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.75" class="h-4 w-4" aria-hidden="true"><path stroke-linejoin="round" d="M12 4 5 12h4.5v8h5v-8H19z" /></svg>
    </button>
    <span class="min-w-6 text-center font-semibold tabular-nums" :class="vote === 1 ? 'text-primary' : vote === -1 ? 'text-error' : 'text-foreground'">{{ score }}</span>
    <button type="button" class="vote-button rounded-full hover:bg-primary/15 disabled:opacity-40" :class="vote === -1 ? 'text-error' : 'text-muted-foreground'" :aria-label="$t('opinions.threads.downvote')" :aria-pressed="vote === -1" :disabled="disabled" @click.prevent="$emit('vote', vote === -1 ? 0 : -1)">
      <svg viewBox="0 0 24 24" :fill="vote === -1 ? 'currentColor' : 'none'" stroke="currentColor" stroke-width="1.75" class="h-4 w-4" aria-hidden="true"><path stroke-linejoin="round" d="M12 20 5 12h4.5V4h5v8H19z" /></svg>
    </button>
  </div>
</template>
<style scoped>
.vote-button { display:flex; align-items:center; justify-content:center; width:30px; height:30px; }
@media(pointer:coarse) { .vote-button { width:40px; height:40px; } }
</style>
