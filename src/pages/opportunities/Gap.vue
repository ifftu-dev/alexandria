<script setup lang="ts">
// Gap view (spec area 2): an opening's goal against the learner's own
// credentials, worked out on this device and sent nowhere. Each unmet skill
// names a course from the goal's learning path. A closed opening keeps its
// goal and gap, labelled closed.
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppButton, EmptyState } from '@/components/ui'
import OrgMark from '@/components/interviews/OrgMark.vue'
import GapList from '@/components/opportunities/GapList.vue'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useOpportunities } from '@/composables/useOpportunities'
import { useGoals } from '@/composables/useGoals'
import { allGroupsMet, shortDate } from '@/utils/opportunity'
import type { CourseRec, OpportunityDetail, OpportunityGap } from '@/types'

const route = useRoute()
const router = useRouter()
const { t, locale } = useI18n()
const opportunities = useOpportunities()
const goals = useGoals()

const phase = ref<'loading' | 'ready' | 'failed'>('loading')
const detail = ref<OpportunityDetail | null>(null)
const gap = ref<OpportunityGap | null>(null)
const courses = ref<Record<string, CourseRec>>({})
const next = ref<CourseRec | null>(null)
const working = ref(false)

const item = computed(() => detail.value?.opportunity ?? null)
const goal = computed(() => (item.value ? opportunities.goalFor(item.value) : undefined))
const closedAt = computed(() => item.value?.closed_at ?? goal.value?.closed_at ?? null)
const allMet = computed(() => !!gap.value && allGroupsMet(gap.value.groups))

usePhoneTopBar(() => ({ title: t('opportunities.gapPage.phoneTitle'), backTo: '/goals' }))

async function load() {
  const id = String(route.params.id)
  phase.value = 'loading'
  try {
    detail.value = await opportunities.get(id)
    gap.value = await opportunities.gap(id)
  } catch {
    phase.value = 'failed'
    return
  }
  phase.value = 'ready'
  const current = goal.value
  if (!current) return
  const path = await goals.pathFor(current).catch(() => null)
  const recs: Record<string, CourseRec> = {}
  for (const step of path?.steps ?? []) {
    const first = step.course_recs[0]
    if (first && step.status !== 'earned') recs[step.skill_id] = first
  }
  courses.value = recs
  const available = path?.steps.find((step) => step.status === 'available' && step.course_recs.length > 0)
  next.value = available?.course_recs[0] ?? null
}

onMounted(() => { void load() })

async function makeGoal() {
  if (!item.value) return
  working.value = true
  try {
    await opportunities.makeGoal(item.value)
    await load()
  } finally {
    working.value = false
  }
}

async function removeGoal() {
  if (!goal.value) return
  await goals.removeGoal(goal.value.id)
  await router.push('/goals')
}
</script>

<template>
  <div class="mx-auto max-w-6xl space-y-4" data-testid="opportunity-gap-page">
    <RouterLink to="/goals" class="hidden items-center gap-1.5 text-xs font-medium text-muted-foreground hover:text-foreground md:inline-flex">
      <svg class="h-3.5 w-3.5 rtl:-scale-x-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" /></svg>
      {{ t('goals.index.title') }}
    </RouterLink>

    <div v-if="phase === 'loading'" class="animate-pulse space-y-4" role="status" :aria-label="t('opportunities.page.loading')" data-progress>
      <div class="h-7 w-80 max-w-full rounded bg-muted" />
      <div class="card h-64 bg-muted/20" />
    </div>

    <EmptyState v-else-if="phase === 'failed' || !item" illustration="goal" :title="t('opportunities.gapPage.missingTitle')" :description="t('opportunities.gapPage.missingBody')">
      <template #action>
        <AppButton class="max-md:min-h-11" variant="outline" @click="router.push('/goals')">{{ t('goals.index.title') }}</AppButton>
      </template>
    </EmptyState>

    <template v-else>
      <header class="min-w-0">
        <div class="mb-1 flex flex-wrap items-center gap-2">
          <span class="inline-flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
            <OrgMark :name="item.organisation" size="sm" class="h-5! w-5! rounded! text-[0.65rem]!" />
            {{ t('opportunities.gapPage.fromOpening', { org: item.organisation }) }}
          </span>
          <span v-if="closedAt" class="badge badge-secondary">{{ t('opportunities.page.closedBadge') }}</span>
        </div>
        <h1 class="text-xl font-bold text-foreground">{{ item.title }}</h1>
      </header>

      <AppAlert v-if="closedAt" variant="info">{{ t('opportunities.gapPage.closed', { date: shortDate(closedAt, locale) }) }}</AppAlert>
      <AppAlert v-else-if="allMet" variant="success" class="text-emerald-800! dark:text-emerald-300!">{{ t('opportunities.gapPage.allMet') }}</AppAlert>

      <div class="grid items-start gap-5 lg:grid-cols-[minmax(0,1fr)_20rem]">
        <section class="card gap-section min-w-0 p-4 md:p-5">
          <div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
            <h2 class="text-base font-semibold text-foreground">{{ t('opportunities.gapPage.gap') }}</h2>
            <span class="text-xs text-muted-foreground">{{ t('opportunities.gapPage.notScore') }}</span>
          </div>
          <GapList v-if="gap" :groups="gap.groups" :courses="courses" detailed />
        </section>
        <aside class="card gap-section space-y-2.5 p-4">
          <template v-if="!goal">
            <AppButton class="w-full max-md:min-h-11" :loading="working" @click="makeGoal">{{ t('opportunities.page.makeGoal') }}</AppButton>
            <AppButton class="w-full max-md:min-h-11" variant="outline" @click="router.push(`/opportunities/${encodeURIComponent(item.id)}`)">{{ t('opportunities.gapPage.openOpening') }}</AppButton>
          </template>
          <template v-else-if="closedAt">
            <AppButton class="w-full max-md:min-h-11" variant="outline" @click="router.push('/goals')">{{ t('opportunities.gapPage.keepLearning') }}</AppButton>
            <AppButton class="w-full max-md:min-h-11" variant="ghost" @click="removeGoal">{{ t('opportunities.gapPage.removeGoal') }}</AppButton>
          </template>
          <template v-else>
            <AppButton class="w-full max-md:min-h-11" :variant="allMet || !next ? 'primary' : 'secondary'" @click="router.push(`/opportunities/${encodeURIComponent(item.id)}`)">{{ t('opportunities.gapPage.openOpening') }}</AppButton>
            <AppButton v-if="next && !allMet" class="w-full max-md:min-h-11" @click="router.push(`/courses/${encodeURIComponent(next.id)}`)">{{ t('opportunities.gapPage.next', { name: next.title }) }}</AppButton>
          </template>
          <p class="text-xs text-muted-foreground">{{ t('opportunities.gapPage.private') }}</p>
        </aside>
      </div>
    </template>
  </div>
</template>

<style scoped>
@media (max-width: 767px) {
  /* One container level: a page card becomes a plain section at the page
     gutter, set off by a divider. `.card` is unlayered, hence !important. */
  .gap-section { border-width: 1px 0 0 !important; border-radius: 0 !important; background: transparent !important; box-shadow: none !important; padding: 1rem 0 0 !important; }
}
</style>
