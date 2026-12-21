<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { useHomeLearningTrend } from '@/composables/useHomeLearningTrend'

const props = defineProps<{ trend: ReturnType<typeof useHomeLearningTrend>['value'] }>()
const { locale, t } = useI18n()

const hours = (minutes: number, signed = false) => new Intl.NumberFormat(locale.value, {
  style: 'unit',
  unit: 'hour',
  unitDisplay: 'short',
  maximumFractionDigits: 2,
  signDisplay: signed ? 'exceptZero' : 'auto',
}).format(minutes / 60)

const dailyValue = (minutes: number | null) => minutes === null
  ? t('dashboard.home.metrics.noDailyData')
  : new Intl.NumberFormat(locale.value, { style: 'unit', unit: 'minute', unitDisplay: 'long' }).format(minutes)

const chart = computed(() => {
  const trend = props.trend
  if (!trend || trend.unavailable) return null
  const { previous, recent, historyStart, partial, previousMinutes, recentMinutes } = trend
  const interval = new Intl.DateTimeFormat(locale.value, { month: 'short', day: 'numeric', year: 'numeric' })
  const shortDate = new Intl.DateTimeFormat(locale.value, { month: 'short', day: 'numeric' })
  const weekday = new Intl.DateTimeFormat(locale.value, { weekday: 'short' })
  const dayLabel = new Intl.DateTimeFormat(locale.value, { weekday: 'long', month: 'short', day: 'numeric' })
  const maximum = Math.max(1, ...[...previous, ...recent].map(day => day.minutes ?? 0))
  const height = (minutes: number | null) => minutes ? `max(1px, ${minutes / maximum * 100}%)` : undefined
  const range = (week: typeof recent) => {
    const start = week[0]!.date
    const end = week[6]!.date
    const startFormat = start.getFullYear() === end.getFullYear() ? shortDate : interval
    return `${startFormat.format(start)} – ${interval.format(end)}`
  }
  return {
    recentRange: range(recent),
    previousRange: range(previous),
    total: recent.some(day => day.minutes !== null) ? hours(recentMinutes) : '—',
    delta: !partial && historyStart <= previous[0]!.date.getTime() && (recentMinutes > 0 || previousMinutes > 0)
      ? hours(recentMinutes - previousMinutes, true)
      : null,
    note: partial ? 'dashboard.home.metrics.partial'
      : !recentMinutes && !previousMinutes ? 'dashboard.home.metrics.noActivity'
      : historyStart > previous[0]!.date.getTime() ? 'dashboard.home.metrics.newHistory'
      : null,
    days: recent.map((day, index) => {
      const earlier = previous[index]!
      const detail = [earlier, day].map(item => `${dayLabel.format(item.date)} · ${dailyValue(item.minutes)}`).join('\n')
      return {
        label: weekday.format(day.date),
        detail,
        previous: { height: height(earlier.minutes), missing: earlier.minutes === null },
        recent: { height: height(day.minutes), missing: day.minutes === null },
      }
    }),
  } as const
})
</script>

<template>
  <div class="space-y-2" data-testid="home-learning-trend">
    <div class="flex flex-wrap items-start justify-between gap-x-3 gap-y-1">
      <h3 class="text-sm font-semibold">{{ t('dashboard.home.metrics.weeklyTitle') }}</h3>
      <p v-if="chart" class="flex flex-wrap items-baseline gap-x-2 tabular-nums">
        <strong class="text-base" data-testid="home-learning-hours">{{ chart.total }}</strong>
        <span v-if="chart.delta" class="text-xs text-muted-foreground" data-testid="home-learning-change">
          {{ t('dashboard.home.metrics.change', { change: chart.delta }) }}
        </span>
      </p>
    </div>
    <p class="text-xs text-muted-foreground">{{ t('dashboard.home.metrics.weeklyEstimate') }}</p>
    <p v-if="!trend" class="text-xs text-muted-foreground">{{ t('common.actions.loading') }}</p>
    <p v-else-if="!chart" class="text-xs text-muted-foreground">{{ t('dashboard.home.metrics.unavailable') }}</p>
    <template v-else>
      <ul class="trend-chart" role="list">
        <li v-for="day in chart.days" :key="day.label" class="min-w-0" :title="day.detail">
          <span class="sr-only">{{ day.detail }}</span>
          <div class="trend-bars" aria-hidden="true">
            <span class="trend-bar trend-previous" :class="{ 'trend-missing': day.previous.missing }" :style="{ height: day.previous.height }" />
            <span class="trend-bar trend-recent" :class="{ 'trend-missing': day.recent.missing }" :style="{ height: day.recent.height }" />
          </div>
          <div class="trend-label" aria-hidden="true">{{ day.label }}</div>
        </li>
      </ul>
      <div class="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
        <span class="trend-legend"><span class="trend-recent" aria-hidden="true" /><bdi>{{ chart.recentRange }}</bdi></span>
        <span class="trend-legend"><span class="trend-previous" aria-hidden="true" /><bdi>{{ chart.previousRange }}</bdi></span>
      </div>
      <p v-if="chart.note" class="text-xs text-muted-foreground">{{ t(chart.note) }}</p>
    </template>
  </div>
</template>

<style scoped>
.trend-chart {
  display: grid;
  grid-template-columns: repeat(7, minmax(0, 1fr));
  gap: 0.25rem;
}
.trend-bars {
  display: flex;
  height: 3rem;
  align-items: flex-end;
  justify-content: center;
  gap: 0.1875rem;
  border-block-end: 1px solid var(--app-border);
}
.trend-bar {
  width: min(32%, 0.875rem);
  border-radius: 0.1875rem 0.1875rem 0 0;
}
.trend-missing {
  border-block-end: 1px dashed var(--app-muted-foreground);
  margin-block-end: 2px;
}
.trend-recent { background: var(--app-success); }
.trend-previous { background: var(--app-muted-foreground); }
.trend-label {
  margin-block-start: 0.25rem;
  text-align: center;
  overflow-wrap: anywhere;
  font-size: 0.6875rem;
  color: var(--app-muted-foreground);
}
.trend-legend {
  display: inline-flex;
  align-items: center;
  gap: 0.375rem;
}
.trend-legend span {
  width: 0.5rem;
  height: 0.5rem;
  border-radius: 0.125rem;
}
</style>
