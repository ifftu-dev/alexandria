<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { spanLength } from '@/utils/shortAge'
import type { CouncilProposal } from '@/types'
const props = defineProps<{ proposal: CouncilProposal; now: number }>()
const { t } = useI18n()
const left = computed(() => spanLength(t, (props.proposal.status === 'discussion' ? props.proposal.voting_opens_at : props.proposal.voting_closes_at) - props.now))
</script>
<template>
  <span v-if="proposal.status === 'voting'" class="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-primary/10 px-2.5 py-1 text-xs font-semibold text-primary-text"><span class="h-1.5 w-1.5 rounded-full bg-primary" aria-hidden="true" />{{ $t('governance.status.voting', { left }) }}</span>
  <span v-else-if="proposal.status === 'discussion'" class="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-muted px-2.5 py-1 text-xs font-semibold text-muted-foreground">{{ $t('governance.status.discussion', { left }) }}</span>
  <span v-else-if="proposal.status === 'counting'" class="inline-flex shrink-0 items-center gap-1.5 rounded-full bg-governance-muted px-2.5 py-1 text-xs font-semibold text-governance-dark">{{ $t('governance.status.counting') }}</span>
  <span v-else-if="proposal.status === 'passed'" class="inline-flex shrink-0 items-center gap-1 rounded-full bg-success/15 px-2.5 py-1 text-xs font-semibold text-green-700 dark:text-green-400"><svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><path d="m5 12 5 5L20 7" /></svg>{{ $t('governance.status.passed') }}</span>
  <span v-else class="inline-flex shrink-0 items-center gap-1 rounded-full bg-error/10 px-2.5 py-1 text-xs font-semibold text-error"><svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><path d="M6 6l12 12M18 6 6 18" /></svg>{{ $t('governance.status.rejected') }}</span>
</template>
