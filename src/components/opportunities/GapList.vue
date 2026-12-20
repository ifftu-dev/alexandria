<script setup lang="ts">
// The learner's gap against an opening: one row per asked skill, grouped as
// the employer grouped them, with "x of n met" against each group's own
// minimum. Marks follow the learning path's (✓ met, ▶ below, ○ missing) plus
// "?" for a skill the device does not know, shown by its id. Levels use the
// app's Bloom steps: earned = the level held, aim = the level asked. Not a
// match score.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppBadge } from '@/components/ui'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { kindOfType } from '@/components/credential/credentialKind'
import { bloomBadge, bloomName } from '@/utils/bloom'
import { gapCounts } from '@/utils/opportunity'
import type { CourseRec, GapState, GroupProgress } from '@/types'

const props = defineProps<{
  groups: GroupProgress[]
  /** Credentials on every row and a course for each unmet one (the gap view). */
  detailed?: boolean
  /** A course to take per skill, from the goal's learning path. */
  courses?: Record<string, CourseRec>
}>()
const { t } = useI18n()

const STATES: readonly GapState[] = ['met', 'below', 'missing', 'unknown_skill']
const META: Record<GapState, { mark: string; tone: string }> = {
  met: { mark: '✓', tone: 'text-emerald-800 dark:text-emerald-400' },
  below: { mark: '▶', tone: 'text-warning-text dark:text-amber-300' },
  missing: { mark: '○', tone: 'text-muted-foreground' },
  unknown_skill: { mark: '?', tone: 'text-muted-foreground' },
}
const counts = computed(() => gapCounts(props.groups))
const level = (rank: number) => t(`common.bloom.${bloomName(rank)}`)
const badgeTone = (rank: number) => bloomBadge(bloomName(rank))

function heading(group: GroupProgress): string {
  if (group.mode === 'all') return t('opportunities.gap.groupAll')
  if (group.mode === 'any') return t('opportunities.gap.groupAny', { total: group.total })
  return t('opportunities.gap.groupAtLeast', { minimum: group.minimum, total: group.total })
}
</script>

<template>
  <div class="space-y-4" data-gap-list>
    <div class="flex flex-wrap items-center gap-1.5 text-xs" role="list" :aria-label="t('opportunities.gap.summary')">
      <template v-for="state in STATES" :key="state">
        <span v-if="counts[state]" role="listitem" class="inline-flex items-center gap-1 rounded-full border border-border bg-card px-2.5 py-1 font-medium" :data-gap-count="state">
          <span :class="META[state].tone" aria-hidden="true">{{ META[state].mark }}</span>
          <span class="text-foreground">{{ t(`opportunities.gap.count.${state}`, { count: counts[state] }, counts[state]) }}</span>
        </span>
      </template>
    </div>
    <section v-for="(group, index) in groups" :key="index" class="space-y-1.5">
      <header class="flex items-center justify-between gap-2">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
          {{ heading(group) }}<template v-if="group.priority !== 'essential' && group.priority !== 'mandatory'"> · {{ t(`opportunities.gap.priority.${group.priority}`) }}</template>
        </h3>
        <span class="shrink-0 text-xs tabular-nums" :class="group.met >= group.minimum ? 'font-semibold text-emerald-800 dark:text-emerald-400' : 'text-muted-foreground'" data-group-met>
          {{ t('opportunities.gap.groupMet', { met: group.met, minimum: group.minimum }) }}
        </span>
      </header>
      <ol class="gap-rows divide-y divide-border/70 rounded-xl border border-border bg-card">
        <li v-for="row in group.rows" :key="row.skill_id" class="flex items-start gap-3 px-3 py-2.5" :class="{ 'gap-row--below': row.state === 'below' }" :data-gap-row="row.state">
          <span class="gap-mark mt-0.5" :class="META[row.state].tone" aria-hidden="true">{{ META[row.state].mark }}</span>
          <div class="min-w-0 flex-1">
            <div class="flex flex-wrap items-center gap-x-2 gap-y-1">
              <span v-if="row.skill_name" class="text-sm font-medium text-foreground">{{ row.skill_name }}</span>
              <span v-else class="font-mono text-xs text-foreground">{{ row.skill_id }}</span>
              <AppBadge :variant="badgeTone(row.min_bloom)" class="text-[0.65rem]" :class="['primary', 'accent'].includes(badgeTone(row.min_bloom)) ? 'dark:text-indigo-300!' : ''">
                <span class="sr-only">{{ t('opportunities.gap.asks') }} </span>{{ level(row.min_bloom) }}
              </AppBadge>
            </div>
            <p v-if="row.state !== 'met'" class="mt-0.5 text-xs" :class="META[row.state].tone">
              <template v-if="row.state === 'below'">{{ t('opportunities.gap.below', { held: level(row.held_bloom ?? 0), asked: level(row.min_bloom) }) }}</template>
              <template v-else-if="row.state === 'missing'">{{ t('opportunities.gap.missing') }}</template>
              <template v-else>{{ t('opportunities.gap.unknown') }}</template>
            </p>
            <div v-if="row.state !== 'unknown_skill'" class="mt-1">
              <BloomSteps :earned="row.held_bloom" :aim="row.min_bloom" size="sm" />
            </div>
            <div v-if="row.credentials.length && (detailed || row.state === 'met')" class="mt-1.5 flex flex-wrap gap-1.5">
              <RouterLink v-for="credential in row.credentials" :key="credential.id" :to="`/credentials/${encodeURIComponent(credential.id)}`"
                class="inline-flex items-center gap-1.5 rounded-full px-2 py-0.5 text-[0.7rem] font-medium" :class="kindOfType([credential.credential_type]).badge">
                <svg viewBox="0 0 24 24" class="h-3 w-3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="kindOfType([credential.credential_type]).icon" /></svg>
                {{ t(kindOfType([credential.credential_type]).short) }} · {{ level(credential.level) }}
              </RouterLink>
            </div>
            <div v-if="detailed && (row.state === 'below' || row.state === 'missing') && courses?.[row.skill_id]" class="mt-1.5 flex flex-wrap gap-1.5">
              <RouterLink :to="`/courses/${encodeURIComponent(courses[row.skill_id]!.id)}`" class="course-pill">{{ courses[row.skill_id]!.title }}</RouterLink>
            </div>
          </div>
        </li>
      </ol>
    </section>
  </div>
</template>

<style scoped>
.gap-mark { width: 1.1rem; text-align: center; font-size: 0.85rem; line-height: 1.4; flex-shrink: 0; font-weight: 600; }
.gap-row--below { background: color-mix(in srgb, var(--app-warning) 6%, transparent); }
.course-pill { font-size: 0.7rem; padding: 0.15rem 0.6rem; border-radius: 999px; background: var(--app-muted); color: var(--app-foreground); }
.course-pill:hover { background: color-mix(in srgb, var(--app-muted) 70%, var(--app-border)); }
/* Phone: the list is one card per row set; it keeps its row dividers. The
   page section around it is already flat, so this is the one container. */
</style>
