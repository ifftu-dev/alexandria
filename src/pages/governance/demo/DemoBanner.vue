<script setup lang="ts">
defineProps<{ network: string; compact?: boolean }>()
</script>
<template>
  <div class="flex items-start gap-3 rounded-xl border border-governance/30 bg-governance-muted px-3.5 py-2.5 text-governance-dark" role="note">
    <svg class="mt-0.5 h-4 w-4 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M9 3h6M10 3v6L4.5 18.5A1.7 1.7 0 0 0 6 21h12a1.7 1.7 0 0 0 1.5-2.5L14 9V3M7 15h10" stroke-linecap="round" stroke-linejoin="round" /></svg>
    <p class="min-w-0 text-xs leading-relaxed">
      <span class="font-semibold">{{ $t('governance.banner.title') }}</span>
      {{ ' ' }}<span v-if="!compact" class="hidden sm:inline">{{ $t('governance.banner.long', { network }) }}</span><span :class="compact ? '' : 'sm:hidden'">{{ $t('governance.banner.short', { network }) }}</span>
    </p>
  </div>
</template>
