<script setup lang="ts">
// An opening (spec area 1): pay, verification and measured facts first, then
// the learner's skill gap, the process and change notices. Desktop pins the
// actions and facts in the right column; phone keeps the facts above the gap
// and the actions in a bar above the tab bar.
//
// `/opportunities/open` reads the listing a link or directory staged (see
// `useOpportunities`), then replaces itself with the opening's own route.
// Reading tells the employer nothing. Apply opens the apply sheet
// (`ApplySheet`) through `?sheet=apply`.
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppAlert, AppButton, EmptyState } from '@/components/ui'
import OrgMark from '@/components/interviews/OrgMark.vue'
import VerificationBadge from '@/components/opportunities/VerificationBadge.vue'
import EmployerFactTiles from '@/components/opportunities/EmployerFactTiles.vue'
import GapList from '@/components/opportunities/GapList.vue'
import OrganisationsOff from '@/components/opportunities/OrganisationsOff.vue'
import { organisationsOff, useOrganisationsOn } from '@/composables/useOrganisationsOn'
import ApplySheet from '@/components/applications/ApplySheet.vue'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useOpportunities } from '@/composables/useOpportunities'
import { effortParts, isClosed, shortDate } from '@/utils/opportunity'
import type { OpportunityDetail, OpportunityGap } from '@/types'

const props = defineProps<{ opening?: boolean }>()
const route = useRoute()
const router = useRouter()
const { t, locale } = useI18n()
const opportunities = useOpportunities()

type Phase = 'loading' | 'ready' | 'failed' | 'gone' | 'off'
const phase = ref<Phase>('loading')
const detail = ref<OpportunityDetail | null>(null)
const gap = ref<OpportunityGap | null>(null)
/** The last read failed: the page shows the saved copy. */
const stale = ref(false)
const organisationsOn = useOrganisationsOn()
const working = ref(false)
const notice = ref('')
const actionError = ref('')

const item = computed(() => detail.value?.opportunity ?? null)
const closed = computed(() => !!item.value && isClosed(item.value))
const goal = computed(() => (item.value ? opportunities.goalFor(item.value) : undefined))
const level = computed(() => item.value?.verification_level ?? null)
const deviceChecked = computed(() =>
  !!item.value?.domain_checked_at && (level.value === 'domain_verified' || level.value === 'entity_verified'))
/** The domain's own record lists the key the Cloud names for the organisation. */
const domainBound = computed(() => deviceChecked.value && !!item.value?.domain_bound_at)
const pay = computed(() => {
  const o = item.value
  if (!o) return ''
  const basis = o.pay_basis ? t(`opportunities.page.payBasis.${o.pay_basis}`) : ''
  if (basis && o.pay_range) return t('opportunities.page.payWithBasis', { basis, range: o.pay_range })
  return basis || o.pay_range || t('opportunities.page.payNotStated')
})
const effort = computed(() => {
  const minutes = item.value?.effort_minutes
  if (!minutes) return ''
  const parts = effortParts(minutes)
  const time = t(`opportunities.page.effort.${parts.unit}`, { count: parts.count }, parts.count)
  const stages = item.value?.stages.length ?? 0
  return stages > 0 ? t('opportunities.page.effortStages', { time, count: stages }, stages) : t('opportunities.page.effortOnly', { time })
})
const subtitle = computed(() => [item.value?.organisation, item.value?.location, item.value?.schedule].filter(Boolean).join(' · '))
const sheet = computed(() => route.query.sheet === 'apply' && !!item.value && !closed.value)

usePhoneTopBar(() => ({ title: t('opportunities.page.phoneTitle'), backTo: '/opportunities' }))

async function loadGap(id: string) {
  gap.value = await opportunities.gap(id).catch(() => null)
}

function failed(cause: unknown): Phase {
  if (organisationsOff(cause)) return 'off'
  return String(cause).includes('not_available') ? 'gone' : 'failed'
}

async function openStaged() {
  phase.value = 'loading'
  try {
    const opened = await opportunities.openStaged()
    if (!opened) {
      await router.replace('/opportunities')
      return
    }
    await router.replace(`/opportunities/${encodeURIComponent(opened.opportunity.id)}`)
  } catch (cause) {
    phase.value = failed(cause)
  }
}

async function load(id: string) {
  phase.value = 'loading'
  stale.value = false
  try {
    detail.value = await opportunities.get(id)
  } catch {
    phase.value = 'failed'
    return
  }
  phase.value = 'ready'
  await loadGap(id)
  // Read the listing again behind the saved copy. A closed or withdrawn
  // listing comes back marked closed; a failed read leaves the copy shown.
  // Nothing is read while organisations are off; the page says so instead.
  if (!organisationsOn.value) return
  try {
    detail.value = await opportunities.refresh(id)
    await loadGap(id)
  } catch {
    stale.value = true
  }
}

function retry() {
  if (props.opening) void openStaged()
  else void load(String(route.params.id))
}

watch(() => route.params.id, (id) => { if (!props.opening && id) void load(String(id)) })
onMounted(() => {
  void opportunities.load().catch(() => {})
  retry()
})

async function makeGoal() {
  if (!item.value) return
  working.value = true
  actionError.value = ''
  try {
    const made = await opportunities.makeGoal(item.value)
    notice.value = t('opportunities.page.goalMade', { label: made.label })
  } catch (cause) {
    actionError.value = t('opportunities.page.goalFailed', { error: String(cause) })
  } finally {
    working.value = false
  }
}

function openGoal() {
  if (item.value) void router.push(`/opportunities/${encodeURIComponent(item.value.id)}/gap`)
}

async function remove() {
  if (!item.value) return
  await opportunities.remove(item.value.id)
  await router.push('/opportunities')
}

function openApply() {
  void router.replace({ query: { ...route.query, sheet: 'apply' } })
}

function closeApply() {
  const { sheet: _sheet, ...query } = route.query
  void router.replace({ query })
}
</script>

<template>
  <div class="mx-auto max-w-[96rem] pb-4 [overflow-wrap:anywhere]" data-testid="opportunity-page">
    <!-- Loading: the course page's skeleton shape -->
    <div v-if="phase === 'loading'" class="animate-pulse space-y-5" role="status" :aria-label="t('opportunities.page.loading')" data-progress>
      <div class="flex items-start gap-4">
        <div class="h-11 w-11 shrink-0 rounded-lg bg-muted" />
        <div class="min-w-0 flex-1 space-y-2">
          <div class="h-5 w-28 rounded-full bg-muted" />
          <div class="h-7 w-80 max-w-full rounded bg-muted" />
          <div class="h-4 w-56 max-w-full rounded bg-muted" />
        </div>
      </div>
      <div class="flex flex-wrap gap-2"><div v-for="i in 4" :key="i" class="h-7 w-28 rounded-lg bg-muted/60" /></div>
      <div class="grid grid-cols-1 gap-5 lg:grid-cols-[minmax(0,1fr)_clamp(17rem,30%,24rem)]">
        <div class="card op-section space-y-3 p-5"><div class="h-5 w-32 rounded bg-muted" /><div v-for="i in 5" :key="i" class="h-12 rounded-lg bg-muted/40" /></div>
        <div class="hidden space-y-3 lg:block"><div class="card h-40 bg-muted/20 p-5" /><div v-for="i in 3" :key="i" class="h-16 rounded-xl bg-muted/40" /></div>
      </div>
    </div>

    <OrganisationsOff v-else-if="phase === 'off'" />
    <EmptyState v-else-if="phase === 'failed' || phase === 'gone'" illustration="network"
      :title="phase === 'gone' ? t('opportunities.page.goneTitle') : t('opportunities.page.failedTitle')"
      :description="phase === 'gone' ? t('opportunities.page.goneBody') : t('opportunities.page.failedBody')"
      data-testid="opportunity-failed">
      <template #action>
        <div class="flex flex-wrap justify-center gap-2">
          <AppButton v-if="phase === 'failed'" class="max-md:min-h-11" @click="retry">{{ t('opportunities.page.retry') }}</AppButton>
          <AppButton class="max-md:min-h-11" variant="outline" @click="router.push('/opportunities')">{{ t('opportunities.list.title') }}</AppButton>
        </div>
      </template>
    </EmptyState>

    <div v-else-if="item" class="space-y-4 md:space-y-5">
      <RouterLink to="/opportunities" class="hidden items-center gap-1.5 text-xs font-medium text-muted-foreground hover:text-foreground md:inline-flex">
        <svg class="h-3.5 w-3.5 rtl:-scale-x-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" /></svg>
        {{ t('opportunities.list.title') }}
      </RouterLink>

      <OrganisationsOff v-if="!organisationsOn" />
      <AppAlert v-if="stale" variant="warning" data-testid="opportunity-stale">{{ t('opportunities.page.stale', { date: shortDate(item.refreshed_at, locale) }) }}</AppAlert>

      <header class="flex items-start gap-3 md:gap-4">
        <OrgMark :name="item.organisation" />
        <div class="min-w-0 flex-1">
          <div class="mb-1.5 flex flex-wrap items-center gap-2">
            <VerificationBadge :level="level" />
            <span v-if="closed" class="badge badge-secondary">{{ t('opportunities.page.closedBadge') }}</span>
            <span v-if="deviceChecked" class="inline-flex items-center gap-1 text-xs text-muted-foreground" data-testid="device-domain-check">
              <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" /></svg>
              {{ domainBound ? t('opportunities.verification.domainChecked') : t('opportunities.verification.deviceChecked') }}
            </span>
          </div>
          <h1 class="text-xl font-bold tracking-tight text-foreground md:text-2xl">{{ item.title }}</h1>
          <p class="mt-1 text-sm text-muted-foreground">{{ subtitle }}</p>
        </div>
      </header>

      <p v-if="level === 'unverified'" role="note" class="rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs text-warning-text dark:text-amber-300">
        {{ item.domain ? t('opportunities.verification.unverifiedNoteDomain', { domain: item.domain }) : t('opportunities.verification.unverifiedNote') }}
      </p>
      <AppAlert v-if="closed" variant="info">
        {{ goal ? t('opportunities.page.closedWithGoal', { date: shortDate(item.closed_at, locale) }) : t('opportunities.page.closed', { date: shortDate(item.closed_at, locale) }) }}
      </AppAlert>
      <p v-if="notice" role="status" class="text-sm text-success-text">{{ notice }}</p>
      <p v-if="actionError" role="alert" class="text-sm text-destructive">{{ actionError }}</p>

      <section class="flex flex-wrap items-center gap-1.5" :aria-label="t('opportunities.page.details')">
        <span class="op-pill op-pill--pay"><strong dir="auto">{{ pay }}</strong></span>
        <span v-if="item.closes_at" class="op-pill" :class="{ 'line-through': closed }">{{ t('opportunities.page.closes', { date: shortDate(item.closes_at, locale) }) }}</span>
        <span v-if="effort" class="op-pill">{{ effort }}</span>
        <span v-if="item.start_date" class="op-pill">{{ t('opportunities.page.starts', { date: shortDate(item.start_date, locale) }) }}</span>
        <span v-if="item.native_requirements" class="op-pill">
          <svg class="h-3.5 w-3.5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" /></svg>
          <bdi>{{ item.native_requirements }}</bdi>
        </span>
      </section>

      <div class="lg:hidden">
        <EmployerFactTiles compact :facts="detail?.facts ?? null" />
      </div>

      <div class="grid grid-cols-1 items-start gap-5 lg:grid-cols-[minmax(0,1fr)_clamp(17rem,30%,24rem)]">
        <div class="min-w-0 space-y-4">
          <section class="card op-section p-4 md:p-5" data-testid="opportunity-gap">
            <div class="mb-3 flex flex-wrap items-baseline justify-between gap-2">
              <h2 class="text-base font-semibold text-foreground">{{ t('opportunities.page.gapTitle') }}</h2>
              <span class="text-xs text-muted-foreground">{{ t('opportunities.page.gapNote') }}</span>
            </div>
            <GapList v-if="gap" :groups="gap.groups" />
            <p v-else class="text-sm text-muted-foreground">{{ t('opportunities.page.noSkills') }}</p>
          </section>

          <section v-if="item.stages.length || item.process" class="card op-section p-4 md:p-5">
            <h2 class="mb-3 text-base font-semibold text-foreground">{{ t('opportunities.page.process') }}</h2>
            <ol v-if="item.stages.length" class="grid gap-2" :class="item.stages.length >= 4 ? 'sm:grid-cols-4' : item.stages.length === 3 ? 'sm:grid-cols-3' : 'sm:grid-cols-2'">
              <li v-for="(stage, index) in item.stages" :key="stage.key || index" class="flex items-center gap-2.5 rounded-lg bg-muted/40 px-3 py-2 sm:flex-col sm:items-start sm:gap-1">
                <span class="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-primary/12 text-xs font-semibold text-primary tabular-nums dark:text-indigo-300">{{ index + 1 }}</span>
                <span class="min-w-0 flex-1 text-sm font-medium text-foreground">{{ stage.label }}</span>
                <span class="text-xs text-muted-foreground tabular-nums">{{ stage.expected_minutes ? t('opportunities.page.minutes', { count: stage.expected_minutes }) : '—' }}</span>
              </li>
            </ol>
            <p v-if="item.process" class="whitespace-pre-line text-sm text-muted-foreground" :class="{ 'mt-3': item.stages.length }">{{ item.process }}</p>
          </section>

          <section v-if="item.responsibilities || item.eligibility" class="card op-section space-y-3 p-4 md:p-5">
            <h2 class="text-base font-semibold text-foreground">{{ t('opportunities.page.aboutRole') }}</h2>
            <p v-if="item.responsibilities" class="whitespace-pre-line text-sm text-foreground">{{ item.responsibilities }}</p>
            <div v-if="item.eligibility">
              <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('opportunities.page.eligibility') }}</h3>
              <p class="mt-1 whitespace-pre-line text-sm text-foreground">{{ item.eligibility }}</p>
            </div>
          </section>

          <section v-for="change in item.notices" :key="change.id || change.created_at" class="op-section flex items-start gap-3 rounded-xl border border-border bg-card px-4 py-3">
            <span class="mt-1.5 h-2 w-2 shrink-0 rounded-full bg-primary" aria-hidden="true" />
            <p class="min-w-0 flex-1 text-sm text-foreground">
              <span class="font-medium">{{ t('opportunities.page.notice', { date: shortDate(change.effective_at ?? change.created_at, locale) }) }}</span>
              <span class="block text-muted-foreground">{{ change.summary }}</span>
              <span v-if="change.details" class="mt-1 block whitespace-pre-line text-xs text-muted-foreground">{{ change.details }}</span>
            </p>
          </section>
        </div>

        <!-- Desktop right column: the pinned actions, then the facts -->
        <aside class="hidden space-y-4 lg:sticky lg:top-0 lg:block">
          <div class="card space-y-3 p-5">
            <p class="text-lg font-semibold text-foreground" dir="auto">{{ pay }}</p>
            <template v-if="closed">
              <AppButton v-if="goal" class="w-full" variant="outline" @click="openGoal">{{ t('opportunities.page.openGoal') }}</AppButton>
              <AppButton class="w-full" variant="ghost" @click="remove">{{ t('opportunities.page.remove') }}</AppButton>
            </template>
            <template v-else>
              <AppButton class="w-full" :disabled="stale" data-testid="opportunity-apply" @click="openApply">{{ t('opportunities.page.apply') }}</AppButton>
              <AppButton v-if="goal" class="w-full" variant="secondary" @click="openGoal">{{ t('opportunities.page.openGoal') }}</AppButton>
              <AppButton v-else class="w-full" variant="secondary" :loading="working" data-testid="opportunity-make-goal" @click="makeGoal">{{ t('opportunities.page.makeGoal') }}</AppButton>
              <p class="text-xs text-muted-foreground">{{ stale ? t('opportunities.page.applyOffline') : t('opportunities.page.readingNote', { org: item.organisation }) }}</p>
            </template>
          </div>
          <div>
            <h2 class="mb-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('opportunities.facts.title') }}</h2>
            <EmployerFactTiles :facts="detail?.facts ?? null" />
          </div>
        </aside>
      </div>

      <!-- Phone: the action bar pinned above the tab bar -->
      <div class="op-actionbar sticky bottom-0 z-10 -mx-4 flex gap-2 border-t border-border bg-card px-4 py-2.5 sm:-mx-6 sm:px-6 lg:hidden">
        <template v-if="closed">
          <AppButton v-if="goal" class="min-h-11 flex-1" variant="outline" @click="openGoal">{{ t('opportunities.page.openGoal') }}</AppButton>
          <AppButton class="min-h-11" :class="{ 'flex-1': !goal }" variant="ghost" @click="remove">{{ t('opportunities.page.remove') }}</AppButton>
        </template>
        <template v-else>
          <AppButton v-if="goal" class="min-h-11 flex-1" variant="secondary" @click="openGoal">{{ t('opportunities.page.openGoal') }}</AppButton>
          <AppButton v-else class="min-h-11 flex-1" variant="secondary" :loading="working" @click="makeGoal">{{ t('opportunities.page.makeGoalShort') }}</AppButton>
          <AppButton class="min-h-11 flex-1" :disabled="stale" @click="openApply">{{ t('opportunities.page.apply') }}</AppButton>
        </template>
      </div>

      <ApplySheet :open="sheet" :opportunity="item" @close="closeApply" />
    </div>
  </div>
</template>

<style scoped>
/* The course page's metadata pill (courses/Detail.vue `.cd-mpill`). */
.op-pill { display: inline-flex; align-items: center; gap: 0.3rem; padding: 0.25rem 0.6rem; border-radius: 0.5rem; font-size: 0.75rem; font-weight: 500;
  background: var(--app-card); border: 1px solid color-mix(in srgb, var(--app-border) 75%, transparent); color: var(--app-muted-foreground); }
.op-pill--pay { color: var(--app-foreground); border-color: color-mix(in srgb, var(--app-primary) 35%, transparent); background: color-mix(in srgb, var(--app-primary) 7%, var(--app-card)); }
.op-actionbar { box-shadow: 0 -6px 16px -12px rgb(0 0 0 / 0.35); }
@media (max-width: 767px) {
  /* The shell pads phone pages for the tab bar; the bar sits on the tab bar. */
  .op-actionbar { bottom: -5.5rem; margin-bottom: -5.5rem; }
  /* One container level: a page card becomes a plain section at the page
     gutter, set off by a divider. `.card` is unlayered, hence !important. */
  .op-section { border-width: 1px 0 0 !important; border-radius: 0 !important; background: transparent !important; box-shadow: none !important; padding: 1rem 0 0 !important; }
}
</style>
