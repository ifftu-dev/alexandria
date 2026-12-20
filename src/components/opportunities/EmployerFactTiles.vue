<script setup lang="ts">
// An employer's measured facts over the last year, as its Cloud computes
// them: response time, feedback on time and employer no-shows. A figure
// Cloud withholds, or a count over nothing, says so and is never drawn as
// zero.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { factsShown, replyParts } from '@/utils/opportunity'
import type { EmployerFacts } from '@/types'

const props = defineProps<{ facts: EmployerFacts | null; compact?: boolean }>()
const { t } = useI18n()

const tiles = computed(() => {
  const facts = props.facts
  const shown = factsShown(facts)
  const reply = facts?.response_hours_median != null ? replyParts(facts.response_hours_median) : null
  return [
    {
      key: 'response',
      label: t('opportunities.facts.response'),
      value: reply ? t(`opportunities.facts.${reply.unit}`, { count: reply.count }, reply.count) : null,
      sub: t('opportunities.facts.responseSub'),
      none: facts ? t('opportunities.facts.notEnoughReplies') : t('opportunities.facts.unread'),
      shown: shown.response,
    },
    {
      key: 'feedback',
      label: t('opportunities.facts.feedback'),
      value: facts ? t('opportunities.facts.ofTotal', { count: facts.feedback_on_time, total: facts.feedback_due }) : null,
      sub: t('opportunities.facts.feedbackSub'),
      none: facts ? t('opportunities.facts.notEnough') : t('opportunities.facts.unread'),
      shown: shown.feedback,
    },
    {
      key: 'noShows',
      label: t('opportunities.facts.noShows'),
      value: facts ? t('opportunities.facts.ofTotal', { count: facts.employer_no_shows, total: facts.interviews_held }) : null,
      sub: t('opportunities.facts.noShowsSub'),
      none: facts ? t('opportunities.facts.notEnough') : t('opportunities.facts.unread'),
      shown: shown.noShows,
    },
  ]
})
</script>

<template>
  <div class="grid gap-2" :class="compact ? 'grid-cols-3' : 'grid-cols-1'" data-employer-facts>
    <div v-for="tile in tiles" :key="tile.key" class="op-kpi" :class="{ 'op-kpi--compact': compact }" :data-fact="tile.key">
      <div class="op-kpi__label">{{ tile.label }}</div>
      <div v-if="!tile.shown" class="op-kpi__value op-kpi__value--none">{{ tile.none }}</div>
      <template v-else>
        <div class="op-kpi__value tabular-nums">{{ tile.value }}</div>
        <div class="op-kpi__sub">{{ tile.sub }}</div>
      </template>
    </div>
  </div>
</template>

<style scoped>
/* The course page's KPI tile (courses/Detail.vue `.cd-kpi`). */
.op-kpi { background: var(--app-card); border: 1px solid color-mix(in srgb, var(--app-border) 70%, transparent); border-radius: 0.75rem; padding: 0.75rem 0.9rem; min-width: 0; }
.op-kpi__label { font-size: 0.7rem; font-weight: 500; color: var(--app-muted-foreground); margin-bottom: 0.25rem; }
.op-kpi__value { font-size: 0.9rem; font-weight: 600; color: var(--app-foreground); line-height: 1.3; }
.op-kpi__value--none { font-size: 0.78rem; font-weight: 500; color: var(--app-muted-foreground); }
.op-kpi__sub { font-size: 0.72rem; color: var(--app-muted-foreground); margin-top: 0.2rem; }
.op-kpi--compact { padding: 0.55rem 0.6rem; }
.op-kpi--compact .op-kpi__sub { font-size: 0.66rem; }
.op-kpi--compact .op-kpi__value--none { font-size: 0.7rem; line-height: 1.25; }
</style>
