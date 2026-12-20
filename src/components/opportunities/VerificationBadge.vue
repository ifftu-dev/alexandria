<script setup lang="ts">
// The organisation's verification level as its Cloud states it, as one
// badge with three words, or "Not stated" when the listing gives none.
// Green text is emerald-800 / emerald-400: the success token reads under
// 4.5:1 as text.
import type { VerificationLevel } from '@/types'

defineProps<{ level: VerificationLevel | null }>()
const SHIELD = 'M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z'
const WARN = 'M12 9v3.75m9-.75a9 9 0 11-18 0 9 9 0 0118 0zm-9 3.75h.008v.008H12v-.008z'
</script>

<template>
  <span v-if="level === 'entity_verified'" class="badge gap-1 bg-emerald-500/15 text-emerald-800 dark:text-emerald-400" data-verification="entity_verified">
    <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="SHIELD" /></svg>
    {{ $t('opportunities.verification.entity_verified') }}
  </span>
  <span v-else-if="level === 'domain_verified'" class="badge badge-primary gap-1 dark:text-indigo-300!" data-verification="domain_verified">
    <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="SHIELD" /></svg>
    {{ $t('opportunities.verification.domain_verified') }}
  </span>
  <span v-else-if="level === 'unverified'" class="badge badge-warning gap-1" data-verification="unverified">
    <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="WARN" /></svg>
    {{ $t('opportunities.verification.unverified') }}
  </span>
  <span v-else class="badge badge-secondary" data-verification="not_stated">
    {{ $t('opportunities.verification.notStated') }}
  </span>
</template>
