<script setup lang="ts">
// One skill's Bloom level as six steps (Remember … Create). Earned steps are
// filled, the current level is filled, taller and ringed, later steps are
// hollow, and the skill's aim is dashed while the learner is below it (on
// goals, a hollow step with a solid highlight border instead). The
// level is always named in text, so nothing depends on colour. With `probe`
// the same steps show the level an interview panel will probe instead of
// one the learner earned.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { BLOOM_ORDER, bloomName } from '@/utils/bloom'

const props = withDefaults(defineProps<{
  /** Earned rank, 0 (remember) … 5 (create); null when nothing is earned. */
  earned: number | null
  /** The skill's intended rank, marked while the learner is below it. */
  aim?: number | null
  /** `sm` for rows and chips; `md` also names the aim. */
  size?: 'sm' | 'md'
  /** `earned` is the level a panel probes, not one the learner holds. */
  probe?: boolean
  /** `highlight` draws the aim as a hollow step with a solid highlight border (goal cards). */
  aimMarker?: 'dashed' | 'highlight'
}>(), { aim: null, size: 'md', probe: false, aimMarker: 'dashed' })

const { t } = useI18n()
const total = BLOOM_ORDER.length
const rank = (value: number | null) => (value === null ? null : BLOOM_ORDER.indexOf(bloomName(value)))
const earnedRank = computed(() => rank(props.earned))
const aimRank = computed(() => {
  const aim = rank(props.aim)
  return aim !== null && (earnedRank.value === null || aim > earnedRank.value) ? aim : null
})
const levelName = (value: number) => t(`common.bloom.${bloomName(value)}`)
const steps = computed(() => BLOOM_ORDER.map((level, index) => ({
  level,
  on: earnedRank.value !== null && index <= earnedRank.value,
  current: earnedRank.value === index,
  aim: aimRank.value === index,
})))
const label = computed(() => {
  if (props.probe && earnedRank.value !== null) {
    return t('skills.bloomSteps.probeLabel', { level: levelName(earnedRank.value), step: earnedRank.value + 1, total })
  }
  const level = earnedRank.value === null
    ? t('skills.bloomSteps.labelNone')
    : t('skills.bloomSteps.label', { level: levelName(earnedRank.value), step: earnedRank.value + 1, total })
  return aimRank.value === null ? level : `${level}. ${t('skills.bloomSteps.aimLabel', { level: levelName(aimRank.value) })}`
})
</script>

<template>
  <span
    class="bloom-steps"
    :class="[`bloom-steps--${size}`, { 'bloom-steps--none': earnedRank === null, 'bloom-steps--aim-highlight': aimMarker === 'highlight' }]"
    role="img"
    :aria-label="label"
    data-bloom-steps
  >
    <span class="bloom-steps__track" aria-hidden="true">
      <i v-for="step in steps" :key="step.level" :class="{ on: step.on, current: step.current, aim: step.aim }" />
    </span>
    <span class="bloom-steps__name" aria-hidden="true">
      <span v-if="probe && earnedRank !== null" class="bloom-steps__of">{{ t('skills.bloomSteps.probes') }}</span>
      <b>{{ earnedRank === null ? t('skills.bloomSteps.notEarned') : levelName(earnedRank) }}</b>
      <span v-if="earnedRank !== null" class="bloom-steps__of">{{ t('skills.bloomSteps.of', { step: earnedRank + 1, total }) }}</span>
      <span v-if="size === 'md' && aimRank !== null" class="bloom-steps__aim">{{ t('skills.bloomSteps.aim', { level: levelName(aimRank) }) }}</span>
    </span>
  </span>
</template>

<style scoped>
.bloom-steps {
  --bloom-on: var(--app-primary);
  --bloom-hollow: color-mix(in srgb, var(--app-muted-foreground) 55%, transparent);
  --bloom-muted: var(--app-muted-foreground);
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  max-width: 100%;
  color: inherit;
  vertical-align: middle;
}
.bloom-steps__track { display: inline-flex; align-items: center; gap: 2px; flex-shrink: 0; }
.bloom-steps__track i {
  display: block;
  width: 12px;
  height: 7px;
  border: 1.5px solid var(--bloom-hollow);
  border-radius: 2px;
  box-sizing: border-box;
}
.bloom-steps--sm { gap: 6px; }
.bloom-steps--sm .bloom-steps__track i { width: 9px; height: 6px; border-width: 1.2px; }
.bloom-steps__track i.on { background: var(--bloom-on); border-color: var(--bloom-on); }
.bloom-steps__track i.current { height: 11px; box-shadow: 0 0 0 2px color-mix(in srgb, var(--bloom-on) 30%, transparent); }
.bloom-steps--sm .bloom-steps__track i.current { height: 10px; }
.bloom-steps__track i.aim { border-style: dashed; border-color: currentColor; }
/* Goals: the aim stays hollow, outlined solid in the readable highlight ink.
   Earned steps are filled and the current one is taller and ringed. */
.bloom-steps--aim-highlight .bloom-steps__track i.aim { border: 2px solid var(--app-primary-ink); }
.bloom-steps--sm.bloom-steps--aim-highlight .bloom-steps__track i.aim { border-width: 1.5px; }
.bloom-steps__name {
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
  min-width: 0;
  overflow: hidden;
  padding-block: 1px;
  font-size: 12px;
  line-height: 1.4;
  white-space: nowrap;
}
.bloom-steps--sm .bloom-steps__name { gap: 4px; font-size: 11px; }
.bloom-steps__name b { font-weight: 650; overflow: hidden; text-overflow: ellipsis; }
.bloom-steps--none .bloom-steps__name b { font-weight: 500; color: var(--bloom-muted); }
.bloom-steps__of { font-size: 11px; color: var(--bloom-muted); font-variant-numeric: tabular-nums; }
.bloom-steps--sm .bloom-steps__of { font-size: 10px; }
.bloom-steps__aim { font-size: 11px; color: var(--bloom-muted); border-bottom: 1px dashed var(--bloom-hollow); }
.bloom-steps--aim-highlight .bloom-steps__aim { border-bottom: 1px solid var(--app-primary-ink); }
</style>
