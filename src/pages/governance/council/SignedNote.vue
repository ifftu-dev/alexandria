<script setup lang="ts">
defineProps<{ title: string }>()
</script>
<template>
  <div class="flex items-center gap-3 rounded-lg bg-success/10 p-3">
    <span class="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-success text-white"><svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><path d="m5 12 5 5L20 7" /></svg></span>
    <div class="min-w-0"><p class="text-sm font-semibold">{{ title }}</p><p class="text-xs text-muted-foreground">{{ $t('governance.vote.final') }}</p></div>
  </div>
</template>
