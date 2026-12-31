<template>
  <div class="flex items-start gap-3 rounded-xl border border-governance/30 bg-governance-muted px-3.5 py-2.5 text-governance-dark" role="note">
    <svg class="mt-0.5 h-4 w-4 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="12" cy="12" r="9" /><path d="M12 11v5M12 8h.01" stroke-linecap="round" /></svg>
    <p class="min-w-0 text-xs leading-relaxed"><span class="font-semibold">{{ $t('governance.banner.title') }}</span> <span class="hidden sm:inline">{{ $t('governance.banner.long') }}</span><span class="sm:hidden">{{ $t('governance.banner.short') }}</span></p>
  </div>
</template>
