<script setup lang="ts">
/**
 * One application this device made (`/applications/:id`): its public stage,
 * its messages (stages, notices, interviews, feedback), the feedback duty,
 * the interview rounds with the no-show report, the credentials it shares,
 * withdrawal and the learning plan from feedback.
 *
 * Withdrawal and stopping a share show as pending until Cloud acknowledges
 * them; the app retries on each discovery pass (and on Check for updates),
 * and says "Withdrawn" only after the acknowledgement.
 */
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { AppAlert, AppButton, AppSpinner, ConfirmDialog, EmptyState } from '@/components/ui'
import OrgMark from '@/components/interviews/OrgMark.vue'
import InterviewRoundCard from '@/components/interviews/InterviewRoundCard.vue'
import FeedbackCard from '@/components/applications/FeedbackCard.vue'
import GuardianAnswer from '@/components/applications/GuardianAnswer.vue'
import HiringTimeline from '@/components/applications/HiringTimeline.vue'
import LearningPlanSheet from '@/components/applications/LearningPlanSheet.vue'
import { credentialSummary } from '@/components/credential/credentialSummary'
import { applicationError, useApplications, type ApplicationError } from '@/composables/useApplications'
import { useGuardianApprovals } from '@/composables/useGuardianApprovals'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useSkillPortfolio } from '@/composables/useSkillPortfolio'
import { extractSkillClaim, type ApplicationDetail, type ApplicationShare, type InterviewRound } from '@/types'

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const api = useApplications()
const portfolio = useSkillPortfolio()
const approvals = useGuardianApprovals()

const detail = ref<ApplicationDetail | null>(null)
const missing = ref(false)
const busy = ref('')
const failure = ref<ApplicationError | null>(null)
const confirmWithdraw = ref(false)
const stopping = ref<ApplicationShare | null>(null)
const reporting = ref<InterviewRound | null>(null)
const planOpen = ref(false)
const now = ref(Date.now())

usePhoneTopBar(() => ({ title: t('applications.page.title'), backTo: '/home' }))

const id = computed(() => String(route.params.id ?? ''))
const app = computed(() => detail.value?.application ?? null)
const org = computed(() => app.value?.organisation ?? '')
const state = computed(() => app.value?.state ?? 'draft')
const pending = computed(() => state.value === 'withdraw_pending')
const withdrawn = computed(() => state.value === 'withdrawn')
const ended = computed(() => withdrawn.value || state.value === 'closed')
const shares = computed(() => (detail.value?.shares ?? []).filter((s) => s.phase !== 'staged'))
const followed = computed(() => !pending.value && !withdrawn.value && !!app.value?.submitted_at)
const criteriaCount = computed(() => detail.value?.feedback?.criteria.length ?? 0)

/** Booked rounds whose start has passed: the employer's absence can be reported once. */
const missed = computed(() => state.value !== 'submitted' ? [] : (detail.value?.rounds ?? []).filter((r) =>
  r.status === 'booked' && !!r.starts_at && new Date(r.starts_at).getTime() <= now.value))

const knownSkill = (id: string) => portfolio.skillName(id) !== id

function time(iso: string | null): string {
  if (!iso) return ''
  const at = new Date(iso)
  return Number.isNaN(at.getTime()) ? '' : new Intl.DateTimeFormat(locale.value, { timeStyle: 'short' }).format(at)
}

/** The listing's planned stages, with the current one marked where Cloud's stage names it. */
const stages = computed(() => {
  const planned = detail.value?.stages ?? []
  const current = planned.findIndex((s) => s.key === app.value?.public_stage)
  return planned.map((s, index) => ({ ...s, done: current >= 0 && index < current, current: index === current }))
})

const BADGE: Record<string, string> = {
  draft: 'badge-secondary',
  awaiting_guardian: 'badge-warning',
  submitted: 'badge-primary',
  withdraw_pending: 'badge-warning',
  withdrawn: 'badge-secondary',
  closed: 'badge-secondary',
}
const badgeLabel = computed(() => {
  if (state.value === 'submitted' && app.value?.public_stage_label) return app.value.public_stage_label
  return t(`applications.state.${state.value}`)
})

function when(iso: string | null | undefined, time = false): string {
  if (!iso) return ''
  const at = new Date(iso)
  if (Number.isNaN(at.getTime())) return ''
  return new Intl.DateTimeFormat(locale.value, time ? { dateStyle: 'medium', timeStyle: 'short' } : { day: 'numeric', month: 'short' }).format(at)
}

function credentialTitle(credentialId: string): string {
  const vc = portfolio.held.value.find((c) => c.id === credentialId)
  if (!vc) return t('applications.page.credential')
  const claim = extractSkillClaim(vc.credentialSubject)
  return claim ? portfolio.skillName(claim.skillId) : credentialSummary(vc, t('credentials.sources.customClaim'))
}

function shareLine(share: ApplicationShare): string {
  if (share.phase === 'revoked') return t('applications.page.stopped', { date: when(share.revoked_at) })
  if (share.phase === 'revoke_pending') return t('applications.page.stopping')
  return share.expires_at ? t('applications.page.until', { date: when(share.expires_at) }) : ''
}

async function act(name: string, work: () => Promise<void>) {
  if (busy.value) return
  busy.value = name
  failure.value = null
  try {
    await work()
  } catch (e) {
    failure.value = applicationError(e)
  } finally {
    busy.value = ''
  }
}

async function load() {
  missing.value = false
  try {
    detail.value = await api.get(id.value)
  } catch {
    detail.value = null
    missing.value = true
    return
  }
  now.value = Date.now()
  // Pending changes are retried and the stage, messages and feedback read
  // again, quietly. Opening the page reads its messages.
  void api.sync(id.value).then((d) => { if (d.application.id === id.value) detail.value = d }).catch(() => undefined)
    .finally(() => { void api.messagesRead(id.value).catch(() => undefined) })
}

function reportNoShow() {
  const round = reporting.value
  reporting.value = null
  if (!round) return
  void act(`noshow:${round.round_id}`, async () => {
    detail.value = await api.reportNoShow(id.value, round.round_id)
  })
}

async function planMade() {
  detail.value = await api.get(id.value).catch(() => detail.value)
}

function refresh() {
  void act('sync', async () => { detail.value = await api.sync(id.value) })
}

function withdraw() {
  confirmWithdraw.value = false
  void act('withdraw', async () => {
    await api.withdraw(id.value)
    detail.value = await api.get(id.value)
  })
}

function stopShare() {
  const share = stopping.value
  stopping.value = null
  if (!share) return
  void act(share.id, async () => {
    await api.revokeShare(id.value, share.id)
    detail.value = await api.get(id.value)
  })
}

/** Re-read this device's copy; nothing is contacted. */
async function reread() {
  const current = id.value
  const fresh = await api.get(current).catch(() => null)
  if (fresh && current === id.value) detail.value = fresh
}

onMounted(() => { void portfolio.refresh() })
watch([() => approvals.mine.value, () => approvals.applicationsSent.value], () => { void reread() })
watch(id, () => { void load() }, { immediate: true })
</script>

<template>
  <div class="mx-auto max-w-6xl space-y-4">
    <button type="button" class="hidden items-center gap-1.5 text-xs font-medium text-muted-foreground hover:text-foreground md:inline-flex" @click="router.back()">
      <svg class="h-3.5 w-3.5 rtl:-scale-x-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" /></svg>
      {{ t('common.actions.back') }}
    </button>

    <EmptyState v-if="missing" illustration="inbox" :title="t('applications.page.notFound')" />
    <div v-else-if="!app" class="flex justify-center py-12"><AppSpinner /></div>

    <template v-else>
      <header class="flex items-start gap-3 md:gap-4">
        <OrgMark :name="org" />
        <div class="min-w-0 flex-1">
          <div class="mb-1 flex flex-wrap items-center gap-2">
            <span class="badge" :class="BADGE[state]" data-testid="application-state">{{ badgeLabel }}</span>
            <span v-if="app.receipt_id" class="font-mono text-xs text-muted-foreground" dir="ltr">{{ app.receipt_id }}</span>
          </div>
          <h1 class="text-xl font-bold tracking-tight text-foreground md:text-2xl" dir="auto">{{ app.title }}</h1>
          <p class="mt-1 text-sm text-muted-foreground">
            <bdi>{{ org }}</bdi> · {{ app.submitted_at ? t('applications.page.applied', { date: when(app.submitted_at) }) : t('applications.page.started', { date: when(app.created_at) }) }}
          </p>
        </div>
      </header>

      <GuardianAnswer :application="app" @cancelled="reread" />
      <AppButton v-if="state === 'draft' && app.opportunity_id" class="max-md:min-h-11" size="sm" data-testid="continue-draft"
        @click="router.push({ path: `/opportunities/${encodeURIComponent(app.opportunity_id)}`, query: { sheet: 'apply' } })">
        {{ t('applications.apply.titles.apply', { org }) }}
      </AppButton>
      <AppAlert v-if="pending" variant="warning" data-testid="withdraw-pending">{{ t('applications.page.pendingAlert', { org }) }}</AppAlert>
      <AppAlert v-if="withdrawn" variant="info">{{ t('applications.page.withdrawnAlert', { org }) }}</AppAlert>
      <p v-if="failure" role="alert" class="text-sm text-error">{{ t(`applications.errors.${failure}`) }}</p>

      <ol v-if="stages.length" class="app-stages flex gap-1 overflow-x-auto rounded-xl border border-border bg-card p-2" :class="{ 'opacity-60': ended }" :aria-label="t('applications.page.stages')">
        <li v-for="(stage, index) in stages" :key="stage.key" class="flex items-center gap-2 rounded-lg px-2 py-1.5"
          :class="[stage.current ? 'min-w-0 flex-1' : 'flex-none md:min-w-0 md:flex-1', stage.current && !ended ? 'bg-primary/10' : '']"
          :aria-current="stage.current ? 'step' : undefined">
          <span class="flex h-6 w-6 shrink-0 items-center justify-center rounded-full text-xs font-semibold"
            :class="stage.done ? 'bg-emerald-500/15 text-emerald-800 dark:text-emerald-400' : stage.current ? 'bg-primary text-primary-foreground' : 'bg-muted text-muted-foreground'">
            {{ stage.done ? '✓' : index + 1 }}
          </span>
          <span class="min-w-0 truncate text-xs font-medium text-foreground" :class="stage.current ? '' : 'hidden md:block'" dir="auto">{{ stage.label }}</span>
        </li>
      </ol>

      <div class="flex flex-col gap-4 lg:grid lg:items-start lg:gap-5 lg:grid-cols-[minmax(0,1fr)_22rem]">
        <div class="min-w-0 space-y-4">
          <FeedbackCard v-if="followed" :feedback="detail!.feedback" :org="org" :skill-name="portfolio.skillName" :known-skill="knownSkill" @plan="planOpen = true" />
          <HiringTimeline :messages="detail!.messages" :application="app" :org="org" :criteria-count="criteriaCount">
            <template #header>
              <div class="flex items-center justify-between gap-2">
                <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('applications.page.timeline') }}</h2>
                <AppButton size="xs" variant="ghost" class="max-md:min-h-11" :loading="busy === 'sync'" @click="refresh">{{ t('applications.page.refresh') }}</AppButton>
              </div>
            </template>
          </HiringTimeline>
        </div>

        <aside class="contents lg:block lg:space-y-4">
          <div v-if="state === 'submitted'" class="-order-1 space-y-4 lg:order-none">
            <InterviewRoundCard :application-id="app.id" />
            <section v-for="round in missed" :key="round.round_id" class="card app-section space-y-2 p-4" data-testid="no-show">
              <p class="text-sm font-semibold text-foreground" dir="auto">{{ round.title || t('hiring.messages.interview') }}</p>
              <p v-if="round.no_show === 'reported'" class="text-xs text-muted-foreground">{{ t('hiring.noShow.reported', { date: when(round.no_show_reported_at) }) }}</p>
              <AppAlert v-else-if="round.no_show === 'pending'" variant="warning" data-testid="no-show-pending">{{ t('hiring.noShow.pending') }}</AppAlert>
              <p v-else-if="round.no_show === 'already_recorded'" class="text-xs text-muted-foreground" data-testid="no-show-already">{{ t('hiring.noShow.alreadyRecorded') }}</p>
              <template v-else>
                <p class="rounded-lg bg-muted/50 px-3 py-2 text-xs text-foreground">{{ t('hiring.noShow.started', { time: time(round.starts_at), org }) }}</p>
                <AppButton class="max-md:min-h-11 w-full" variant="outline" :loading="busy === `noshow:${round.round_id}`" data-testid="report-no-show" @click="reporting = round">
                  {{ t('hiring.noShow.action') }}
                </AppButton>
              </template>
            </section>
          </div>

          <section class="card app-section p-4" data-testid="application-shares">
            <h2 class="text-sm font-semibold text-foreground">{{ t('applications.page.sharedWith', { org }) }}</h2>
            <ul v-if="shares.length" class="mt-2 divide-y divide-border/70">
              <li v-for="share in shares" :key="share.id" class="flex items-center gap-2 py-2" :data-phase="share.phase">
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-sm" :class="share.phase === 'revoked' ? 'text-muted-foreground line-through' : 'text-foreground'" dir="auto">{{ credentialTitle(share.credential_id) }}</span>
                  <span class="block text-xs text-muted-foreground">{{ shareLine(share) }}</span>
                </span>
                <AppButton v-if="share.phase === 'shared' && state === 'submitted'" class="max-md:min-h-11" size="xs" variant="ghost" :loading="busy === share.id" @click="stopping = share">
                  {{ t('applications.page.stop') }}
                </AppButton>
              </li>
            </ul>
            <p v-else class="mt-2 text-sm text-muted-foreground">{{ t('applications.page.nothingShared') }}</p>
          </section>

          <div v-if="!ended && !pending" class="space-y-1 px-1">
            <AppButton size="sm" variant="ghost" class="max-md:min-h-11 px-0! text-error" :loading="busy === 'withdraw'" @click="confirmWithdraw = true">
              {{ t('applications.page.withdraw') }}
            </AppButton>
            <p class="text-xs text-muted-foreground">{{ t('applications.page.deviceOnly') }}</p>
          </div>
          <div v-else-if="pending" class="px-1">
            <AppButton size="sm" variant="outline" class="max-md:min-h-11" :loading="busy === 'sync'" @click="refresh">{{ t('applications.page.retry') }}</AppButton>
          </div>
        </aside>
      </div>
    </template>

    <ConfirmDialog :open="confirmWithdraw" :title="t('applications.page.confirmWithdraw.title')" :confirm-label="t('applications.page.confirmWithdraw.confirm')" confirm-variant="danger"
      @confirm="withdraw" @cancel="confirmWithdraw = false">
      <p class="text-sm text-foreground">{{ t('applications.page.confirmWithdraw.body', { org }) }}</p>
    </ConfirmDialog>
    <ConfirmDialog :open="!!reporting" :title="t('hiring.noShow.confirmTitle', { org })" :confirm-label="t('hiring.noShow.confirm')"
      @confirm="reportNoShow" @cancel="reporting = null">
      <p class="text-sm text-foreground">{{ t('hiring.noShow.confirmBody', { org }) }}</p>
    </ConfirmDialog>
    <LearningPlanSheet v-if="app && detail?.feedback?.state === 'sent'" :open="planOpen" :application="app" @close="planOpen = false" @made="planMade" />
    <ConfirmDialog :open="!!stopping" :title="t('applications.page.confirmStop.title')" :confirm-label="t('applications.page.confirmStop.confirm')" confirm-variant="danger"
      @confirm="stopShare" @cancel="stopping = null">
      <p class="text-sm text-foreground">{{ t('applications.page.confirmStop.body', { org }) }}</p>
    </ConfirmDialog>
  </div>
</template>

<style scoped>
/* Phone: one container level; the stage strip and this card become plain sections. */
@media (max-width: 767px) {
  .app-stages { border-width: 0; border-radius: 0; background: transparent; padding-inline: 0; }
  .app-section { border-width: 1px 0 0; border-radius: 0; background: transparent; box-shadow: none; padding: 1rem 0 0; }
}
</style>
