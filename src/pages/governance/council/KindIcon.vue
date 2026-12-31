<script setup lang="ts">
import type { ProposalKind } from './useCouncils'
defineProps<{ kind: ProposalKind | 'report'; size?: 'sm' | 'md' }>()
</script>
<template>
  <span class="kind-icon flex shrink-0 items-center justify-center rounded-xl" :class="[size === 'sm' ? 'h-9 w-9' : 'h-11 w-11', kind === 'report' ? 'bg-primary/10 text-primary-text' : kind]" aria-hidden="true">
    <svg v-if="kind === 'taxonomy'" class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><circle cx="6" cy="6" r="2.5" /><circle cx="18" cy="6" r="2.5" /><circle cx="12" cy="18" r="2.5" /><path d="M7.5 8 11 15.8M16.5 8 13 15.8" /><path d="M19 15v6M16 18h6" stroke-linecap="round" /></svg>
    <svg v-else-if="kind === 'report'" class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="8" y="8" width="12" height="12" rx="2.5" /><path d="M16 8V6.5A2.5 2.5 0 0 0 13.5 4h-7A2.5 2.5 0 0 0 4 6.5v7A2.5 2.5 0 0 0 6.5 16H8" /></svg>
    <svg v-else class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M4 17a8 8 0 1 1 16 0" stroke-linecap="round" /><path d="m12 17 4-5" stroke-linecap="round" /><circle cx="12" cy="17" r="1.5" fill="currentColor" /></svg>
  </span>
</template>
<style scoped>
.kind-icon.taxonomy { color: #0f766e; background: rgb(15 118 110 / .12); }
.kind-icon.pass_mark { color: #c2410c; background: rgb(194 65 12 / .1); }
:global(.dark) .kind-icon.taxonomy { color: #5eead4; background: rgb(94 234 212 / .12); }
:global(.dark) .kind-icon.pass_mark { color: #fdba74; background: rgb(253 186 116 / .12); }
</style>
