<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { spanLength } from '@/utils/shortAge'
import type { CouncilReport } from '@/types'
const props = defineProps<{ report: CouncilReport; now: number }>()
const { t } = useI18n()
const GOOD = 'bg-success/15 text-green-700 dark:text-green-400'
const QUIET = 'bg-muted text-muted-foreground'
const ACTIVE = 'bg-primary/10 text-primary-text'
const pill = computed((): [string, string] => {
  const r = props.report
  switch (r.stage) {
    case 'reply': return [t(r.reply || r.fixed_at ? 'governance.report.status.replied' : 'governance.report.status.reply'), QUIET]
    case 'review': return [t('governance.report.status.review', { count: r.reviews.filter(x => x.signed).length }), ACTIVE]
    case 'opening': return [t('governance.report.status.opening'), ACTIVE]
    case 'appeal': return [t('governance.report.status.appeal', { left: spanLength(t, (r.deadline ?? props.now) - props.now) }), ACTIVE]
    case 'no_ruling':
    case 'withdrawn': return [t(`governance.report.status.${r.stage}`), QUIET]
    case 'ruled':
      if (r.appeal?.overturned) return [t('governance.report.status.overturned'), QUIET]
      if (r.fix_accepted) return [t('governance.report.status.fixed'), GOOD]
      return [t(`governance.finding.${r.ruling!.finding}`), r.ruling!.finding === 'copied' ? 'bg-error/10 text-error' : r.ruling!.finding === 'credit' ? 'bg-governance-muted text-governance-dark' : GOOD]
  }
})
</script>
<template>
  <span class="shrink-0 rounded-full px-2.5 py-1 text-xs font-semibold" :class="pill[1]">{{ pill[0] }}</span>
</template>
