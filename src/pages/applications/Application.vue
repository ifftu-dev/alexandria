<script setup lang="ts">
/**
 * One application this device made (`/applications/:id`): its public stage,
 * the timeline Cloud keeps, the credentials it shares, and withdrawal.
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
import { credentialSummary } from '@/components/credential/credentialSummary'
import { applicationError, useApplications, type ApplicationError } from '@/composables/useApplications'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useSkillPortfolio } from '@/composables/useSkillPortfolio'
import { extractSkillClaim, type ApplicationDetail, type ApplicationShare } from '@/types'

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const api = useApplications()
const portfolio = useSkillPortfolio()

const detail = ref<ApplicationDetail | null>(null)
const missing = ref(false)
const busy = ref('')
const failure = ref<ApplicationError | null>(null)
const confirmWithdraw = ref(false)
const stopping = ref<ApplicationShare | null>(null)

usePhoneTopBar(() => ({ title: t('applications.page.title'), backTo: '/home' }))

const id = computed(() => String(route.params.id ?? ''))
const app = computed(() => detail.value?.application ?? null)
const org = computed(() => app.value?.organisation ?? '')
const state = computed(() => app.value?.state ?? 'draft')
const pending = computed(() => state.value === 'withdraw_pending')
const withdrawn = computed(() => state.value === 'withdrawn')
const ended = computed(() => withdrawn.value || state.value === 'closed')
const shares = computed(() => (detail.value?.shares ?? []).filter((s) => s.phase !== 'staged'))

/** The listing's planned stages, with the current one marked where Cloud's stage names it. */
const stages = computed(() => {
  const planned = detail.value?.stages ?? []
  const current = planned.findIndex((s) => s.key === app.value?.public_stage)
  return planned.map((s, index) => ({ ...s, done: current >= 0 && index < current, current: index === current }))
})

const BADGE: Record<string, string> = {
  draft: 'badge-secondary',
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
  // Pending changes are retried and the stage read again, quietly.
  void api.sync(id.value).then((d) => { if (d.application.id === id.value) detail.value = d }).catch(() => undefined)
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

onMounted(() => { void portfolio.refresh() })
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
        <section class="min-w-0 space-y-2">
          <div class="flex items-center justify-between gap-2">
            <h2 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('applications.page.timeline') }}</h2>
            <AppButton size="xs" variant="ghost" class="max-md:min-h-11" :loading="busy === 'sync'" @click="refresh">{{ t('applications.page.refresh') }}</AppButton>
          </div>
          <ul class="divide-y divide-border rounded-lg border border-border bg-card">
            <li v-if="pending || withdrawn" class="flex items-start gap-3 px-3 py-3 md:px-4">
              <span class="mt-2 ms-1.5 me-1.5 h-2 w-2 shrink-0 rounded-full" :class="withdrawn ? 'bg-primary' : 'bg-border'" aria-hidden="true" />
              <span class="min-w-0 flex-1">
                <span class="block text-sm font-medium text-foreground">{{ withdrawn ? t('applications.page.withdrawnEvent') : t('applications.page.withdrawalSent') }}</span>
                <span class="mt-0.5 block text-sm text-muted-foreground">{{ withdrawn ? t('applications.page.confirmed', { org }) : t('applications.page.waiting', { org }) }}</span>
                <span class="mt-1 block text-xs text-muted-foreground">{{ when(withdrawn ? app.withdrawn_at : app.withdraw_requested_at, true) }}</span>
              </span>
            </li>
            <li v-for="(event, i) in detail!.events" :key="i" class="flex items-start gap-3 px-3 py-3 md:px-4">
              <span class="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-muted text-muted-foreground" aria-hidden="true">
                <svg class="h-3 w-3 rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M13 7l5 5-5 5M6 12h12" /></svg>
              </span>
              <span class="min-w-0 flex-1">
                <span class="block text-sm font-medium text-foreground" dir="auto">{{ event.label }}</span>
                <span v-if="event.detail" class="mt-0.5 block text-sm text-muted-foreground" dir="auto">{{ event.detail }}</span>
                <span class="mt-1 block text-xs text-muted-foreground">{{ when(event.at, true) }}</span>
              </span>
            </li>
            <li v-if="!detail!.events.length && !pending && !withdrawn" class="px-3 py-3 text-sm text-muted-foreground md:px-4">{{ t('applications.page.noEvents') }}</li>
          </ul>
        </section>

        <aside class="contents lg:block lg:space-y-4">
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
