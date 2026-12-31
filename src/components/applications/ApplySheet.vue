<script setup lang="ts">
/**
 * Apply to an opening (docs/talent-opportunities-spec.md, area 3), in one
 * sheet: what applying involves and the listing's questions, the credentials
 * to share, exactly what the employer will see, then the receipt. Nothing is
 * sent before Next on the first step, which starts the draft on Cloud. An
 * unbacked recovery phrase blocks applying and leads to the backup. A
 * learner under 18 asks their guardian instead of sending: the sheet then
 * waits, and shows the receipt once the application was allowed and sent.
 *
 * Opened by the opportunity page's Apply action (`?sheet=apply`) with the
 * stored opportunity; the listing reference stays on the Rust side.
 */
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppAlert, AppButton, AppInput, AppModal, AppSpinner, AppTextarea, EmptyState } from '@/components/ui'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import GuardianAnswer from './GuardianAnswer.vue'
import { verdictOf } from '@/utils/credentialVerdict'
import { kindOfType } from '@/components/credential/credentialKind'
import { credentialSummary } from '@/components/credential/credentialSummary'
import { applicationError, useApplications, type ApplicationError } from '@/composables/useApplications'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useGuardianApprovals, useSupervision } from '@/composables/useGuardianApprovals'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { useSetting, useSettings } from '@/composables/useSettings'
import { useSkillPortfolio } from '@/composables/useSkillPortfolio'
import { extractSkillClaim, type Application, type ApplicationDetail, type ApplicationForm, type ApplicationSharePreview, type EmployerViewPreview, type GrantsView, type Opportunity, type VerifiableCredential } from '@/types'

const props = defineProps<{
  open: boolean
  opportunity: Opportunity | null
}>()
const emit = defineEmits<{ close: []; submitted: [application: Application] }>()

type Step = 'loading' | 'backup' | 'apply' | 'choose' | 'preview' | 'waiting' | 'receipt'
const SHARE_DAYS = [30, 14, 7] as const

/**
 * A live grant to the same organisation. Grants name the organisation by the
 * domain its signature was checked against, so the match is by that domain,
 * and only for a listing whose Cloud checked the same domain: a name alone
 * never matches.
 */
function grantedTo(opening: Opportunity | null, view: GrantsView): boolean {
  const domain = opening?.domain?.trim().toLowerCase()
  if (!domain || opening?.verification_level === 'unverified' || !opening?.verification_level) return false
  return view.grants.some((g) => g.revokedAt === null && g.orgDomain.trim().toLowerCase() === domain)
}

const { t, locale } = useI18n()
const router = useRouter()
const { invoke } = useLocalApi()
const api = useApplications()
const portfolio = useSkillPortfolio()
const settings = useSettings()
const backedUp = useSetting<boolean>('security.recovery_phrase_backed_up')
const { activeProfile } = useProfiles()
const { isMinor } = useAccountStatus()
const approvals = useGuardianApprovals()
const { severalGuardians, guardianName } = useSupervision()

const step = ref<Step>('loading')
const busy = ref(false)
const failure = ref<ApplicationError | null>(null)
const detail = ref<ApplicationDetail | null>(null)
const form = ref<ApplicationForm>(emptyForm())
const chosen = ref<Set<string>>(new Set())
const shareDays = ref<number>(30)
const previews = ref<Record<string, ApplicationSharePreview>>({})
const view = ref<EmployerViewPreview | null>(null)
const submitted = ref<Application | null>(null)
const hasGrant = ref(false)
let session = 0

function emptyForm(): ApplicationForm {
  return { display_name: '', email: '', summary: '', answers: {}, referral_confirmed: false }
}

const listing = computed(() => props.opportunity)
const org = computed(() => listing.value?.organisation ?? '')
/** The listing's questions arrive with the draft (Cloud's portal read). */
const questions = computed(() => detail.value?.questions ?? [])
const visibleQuestions = computed(() => questions.value.filter((q) => !q.when || form.value.answers[q.when.id] === q.when.equals))

/** Stages after applying, and the effort the listing states. */
const stages = computed(() => listing.value?.stages ?? [])
const effortMinutes = computed(() => {
  const listed = stages.value.reduce((sum, s) => sum + (s.expected_minutes ?? 0), 0)
  return listed || listing.value?.effort_minutes || 0
})
const effort = computed(() => {
  const minutes = effortMinutes.value
  if (!minutes) return ''
  return minutes >= 60
    ? t('applications.apply.hours', { hours: Math.round(minutes / 6) / 10 })
    : t('applications.apply.minutes', { minutes })
})

/** The level each asked skill wants, highest across the listing's groups. */
const asked = computed(() => {
  const map = new Map<string, number>()
  for (const group of listing.value?.groups ?? []) {
    for (const r of group.requirements) map.set(r.skill_id, Math.max(map.get(r.skill_id) ?? 0, r.min_bloom))
  }
  return map
})

interface Row { id: string; vc: VerifiableCredential; title: string; detail: string; kind: ReturnType<typeof kindOfType>; level: number | null; aim: number | null }
const rows = computed<Row[]>(() => portfolio.held.value.map((vc) => {
  const claim = extractSkillClaim(vc.credentialSubject)
  const aim = claim ? asked.value.get(claim.skillId) ?? null : null
  return {
    id: vc.id ?? '',
    vc,
    kind: kindOfType(vc.type),
    title: claim ? portfolio.skillName(claim.skillId) : credentialSummary(vc, t('credentials.sources.customClaim')),
    detail: t(kindOfType(vc.type).short),
    level: claim ? Math.min(5, Math.max(0, Math.round(claim.level))) : null,
    aim,
  }
}).filter((row) => row.id))
const covering = computed(() => rows.value.filter((r) => r.aim !== null))
const others = computed(() => rows.value.filter((r) => r.aim === null))

const stepNumber = computed(() => ({ apply: 1, choose: 2, preview: 3 } as Partial<Record<Step, number>>)[step.value] ?? null)
const title = computed(() => {
  switch (step.value) {
    case 'backup': return t('applications.apply.titles.backup')
    case 'choose': return t('applications.apply.titles.choose')
    case 'preview': return t('applications.apply.titles.preview', { org: org.value })
    case 'waiting': return t('applications.state.awaiting_guardian')
    case 'receipt': return t('applications.apply.titles.receipt')
    default: return t('applications.apply.titles.apply', { org: org.value })
  }
})

const contactValid = computed(() => form.value.display_name.trim() !== '' && /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(form.value.email.trim()))
const answersValid = computed(() => visibleQuestions.value.every((q) => !q.required || (form.value.answers[q.id] ?? '').trim() !== ''))

function reset() {
  session++
  step.value = 'loading'
  busy.value = false
  failure.value = null
  detail.value = null
  form.value = emptyForm()
  chosen.value = new Set()
  shareDays.value = 30
  previews.value = {}
  view.value = null
  submitted.value = null
  hasGrant.value = false
}

async function begin() {
  reset()
  const mine = session
  await settings.initialize().catch(() => undefined)
  if (mine !== session) return
  if (backedUp.ref.value !== true) {
    step.value = 'backup'
    return
  }
  form.value.display_name = activeProfile.value?.display_name ?? ''
  // A draft this device already holds for the opening is resumed without a call.
  const opportunityId = props.opportunity?.id
  const draft = opportunityId
    ? (await api.refresh().catch(() => [])).find((a) => a.opportunity_id === opportunityId && (a.state === 'draft' || a.state === 'awaiting_guardian'))
    : undefined
  if (mine !== session) return
  if (draft) {
    const held = await api.get(draft.id).catch(() => null)
    if (mine !== session) return
    if (held) adopt(held)
  }
  step.value = isMinor.value && detail.value?.application.state === 'awaiting_guardian' ? 'waiting' : 'apply'
  void portfolio.refresh()
  void invoke<GrantsView>('org_grants').then((g) => {
    if (mine !== session) return
    hasGrant.value = grantedTo(props.opportunity, g)
  }).catch(() => undefined)
}

/** Take a draft's saved answers and choices into the sheet. */
function adopt(current: ApplicationDetail) {
  detail.value = current
  if (current.form.display_name || current.form.email) form.value = { ...current.form, answers: { ...current.form.answers } }
  const staged = current.shares.filter((s) => s.phase === 'staged')
  if (staged.length) {
    chosen.value = new Set(staged.map((s) => s.credential_id))
    shareDays.value = current.application.share_days
  }
}

watch(() => [props.open, props.opportunity?.id] as const, ([open]) => { if (open) void begin(); else reset() }, { immediate: true })

function close() {
  reset()
  emit('close')
}

function backUp() {
  close()
  void router.push({ path: '/settings/security', query: { backup: '1' } })
}

function manageAccess() {
  close()
  void router.push('/settings/organisations')
}

/** Run one step's calls; the error names what went wrong, never a body. */
async function run(work: (mine: number) => Promise<void>) {
  if (busy.value) return
  const mine = session
  busy.value = true
  failure.value = null
  try {
    await work(mine)
  } catch (e) {
    if (mine === session) failure.value = applicationError(e)
  } finally {
    if (mine === session) busy.value = false
  }
}

/** Step 1 → 2: start the draft (the first call that sends anything) and save the answers. */
function toChoose() {
  const opportunityId = props.opportunity?.id
  if (!opportunityId || !contactValid.value || !answersValid.value) return
  void run(async (mine) => {
    let current = detail.value
    if (!current) {
      current = await api.start(opportunityId)
      if (mine !== session) return
      adopt(current)
      // The listing's questions arrive with the draft: answer them first.
      if (!answersValid.value) return
    }
    const answers = Object.fromEntries(visibleQuestions.value.map((q) => [q.id, form.value.answers[q.id] ?? '']))
    current = await api.save(current.application.id, { ...form.value, answers })
    if (mine !== session) return
    detail.value = current
    step.value = 'choose'
  })
}

function toggle(id: string, on: boolean) {
  const next = new Set(chosen.value)
  if (on) next.add(id)
  else next.delete(id)
  chosen.value = next
}

/** Step 2 → 3: Cloud's own check of each chosen credential, then stage exactly those. */
function toPreview() {
  const current = detail.value
  if (!current) return
  const id = current.application.id
  void run(async (mine) => {
    const checked: Record<string, ApplicationSharePreview> = {}
    for (const credentialId of chosen.value) checked[credentialId] = await api.preview(id, credentialId)
    if (mine !== session) return
    previews.value = checked
    if (Object.values(checked).some((p) => !p.acceptable)) return
    for (const share of current.shares) {
      if (share.phase === 'staged' && !chosen.value.has(share.credential_id)) await api.unstage(id, share.id)
    }
    for (const credentialId of chosen.value) await api.stage(id, credentialId, shareDays.value)
    const [fresh, employer] = await Promise.all([api.get(id), api.employerView(id)])
    if (mine !== session) return
    detail.value = fresh
    view.value = employer
    step.value = 'preview'
  })
}

function send() {
  const current = detail.value
  if (!current) return
  void run(async (mine) => {
    const application = await api.submit(current.application.id)
    if (mine !== session) return
    if (application.state === 'awaiting_guardian') {
      detail.value = { ...current, application }
      step.value = 'waiting'
      void approvals.refreshMine()
      return
    }
    if (isOver(application)) openEnded(application)
    else received(application)
  })
}

const isOver = (application: Application) => application.state === 'closed' || application.state === 'withdrawn'

/** It ended before it was sent: there is no receipt, and its own page says so. */
function openEnded(application: Application) {
  close()
  void router.push({ name: 'application', params: { id: application.id } })
}

function received(application: Application) {
  submitted.value = application
  step.value = 'receipt'
  emit('submitted', application)
}

/** Follow a waiting application: sent once allowed, else an editable draft. */
async function followGuardian() {
  const current = detail.value
  if (step.value !== 'waiting' || !current) return
  const mine = session
  const fresh = await api.get(current.application.id).catch(() => null)
  if (!fresh || mine !== session || step.value !== 'waiting') return
  detail.value = fresh
  if (fresh.application.state === 'submitted') received(fresh.application)
  else if (isOver(fresh.application)) openEnded(fresh.application)
  else if (fresh.application.state === 'draft') {
    adopt(fresh)
    step.value = 'apply'
  }
}
watch([() => approvals.mine.value, () => approvals.applicationsSent.value], () => { void followGuardian() })

function openApplication() {
  const id = submitted.value?.id
  close()
  if (id) void router.push({ name: 'application', params: { id } })
}

/** What the reviewer's screen reads from one credential, in words. */
function readsOf(credentialId: string): string {
  const fields = [...(previews.value[credentialId]?.fields ?? [])]
  const vc = rows.value.find((r) => r.id === credentialId)?.vc
  if (vc && extractSkillClaim(vc.credentialSubject)) fields.unshift('skill', 'level', 'score')
  return fields.map((f) => t(`applications.apply.fields.${f}`)).join(', ')
}
const rowOf = (credentialId: string) => rows.value.find((r) => r.id === credentialId)

function when(iso: string | null | undefined): string {
  if (!iso) return ''
  const at = new Date(iso)
  return Number.isNaN(at.getTime()) ? '' : new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(at)
}
</script>

<template>
  <AppModal :open="open" phone-sheet max-width="34rem" :title="title" @close="close">
    <template v-if="stepNumber" #header>
      <p class="text-xs font-medium text-muted-foreground">{{ t('applications.apply.step', { n: stepNumber }) }}</p>
      <h2 class="text-base font-semibold"><bdi>{{ title }}</bdi></h2>
    </template>

    <div v-if="step === 'loading'" class="flex justify-center py-8"><AppSpinner /></div>

    <!-- The recovery phrase gate (decision T136). -->
    <div v-else-if="step === 'backup'" class="space-y-3 text-sm" data-testid="apply-backup">
      <div class="flex items-start gap-3">
        <span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-warning/15 text-warning-text dark:text-amber-300" aria-hidden="true">
          <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path stroke-linecap="round" stroke-linejoin="round" d="M15.75 5.25a3 3 0 013 3m3 0a6 6 0 01-7.029 5.912c-.563-.097-1.159.026-1.563.43L10.5 17.25H8.25v2.25H6v2.25H2.25v-2.818c0-.597.237-1.17.659-1.591l6.499-6.499c.404-.404.527-1 .43-1.563A6 6 0 1121.75 8.25z" /></svg>
        </span>
        <p class="text-foreground">{{ t('applications.apply.backup.body') }}</p>
      </div>
      <p class="text-xs text-muted-foreground">{{ t('applications.apply.backup.time') }}</p>
    </div>

    <!-- Step 1: what applying involves, and the listing's questions. -->
    <form v-else-if="step === 'apply'" class="space-y-4" data-testid="apply-questions" @submit.prevent="toChoose">
      <GuardianAnswer v-if="detail" :application="detail.application" />
      <ul class="grid grid-cols-2 gap-2 text-sm">
        <li class="rounded-lg bg-muted/40 px-3 py-2">
          <span class="block text-xs text-muted-foreground">{{ t('applications.apply.process') }}</span>
          <span class="font-medium text-foreground">
            {{ t('applications.apply.stages', { count: stages.length }, stages.length) }}<template v-if="effort"> · {{ effort }}</template>
          </span>
        </li>
        <li class="rounded-lg bg-muted/40 px-3 py-2">
          <span class="block text-xs text-muted-foreground">{{ t('applications.apply.interviews') }}</span>
          <span class="font-medium text-foreground">{{ t('applications.apply.inApp') }}</span>
        </li>
      </ul>
      <p v-if="listing?.process" class="text-sm text-muted-foreground" dir="auto">{{ listing.process }}</p>
      <p v-if="listing?.native_requirements" class="text-sm text-muted-foreground" dir="auto">{{ listing.native_requirements }}</p>
      <AppInput v-model="form.display_name" :label="t('applications.apply.name')" autocomplete="name" required :maxlength="150" />
      <AppInput v-model="form.email" type="email" :label="t('applications.apply.email')" :hint="t('applications.apply.emailHint')" autocomplete="email" required :maxlength="254" />
      <template v-for="q in visibleQuestions" :key="q.id">
        <label v-if="q.kind === 'yesNo'" class="block">
          <span class="label text-xs text-muted-foreground" dir="auto">{{ q.label }}</span>
          <select v-model="form.answers[q.id]" class="input min-h-11" :required="q.required">
            <option value="">{{ t('applications.apply.pick') }}</option>
            <option value="yes">{{ t('applications.apply.yes') }}</option>
            <option value="no">{{ t('applications.apply.no') }}</option>
          </select>
        </label>
        <AppTextarea v-else :model-value="form.answers[q.id] ?? ''" :label="q.label" :rows="3" :maxlength="2000" :required="q.required"
          @update:model-value="(v: string) => (form.answers = { ...form.answers, [q.id]: v })" />
      </template>
      <AppAlert variant="info">{{ t('applications.apply.blind') }}</AppAlert>
      <p v-if="hasGrant" class="text-xs text-muted-foreground" data-testid="apply-grant-note">
        {{ t('applications.apply.grantNote', { org }) }}
        <button type="button" class="link" @click="manageAccess">{{ t('applications.apply.manageAccess') }}</button>
      </p>
    </form>

    <!-- Step 2: the learner's credentials; none preselected, those covering an asked skill first. -->
    <div v-else-if="step === 'choose'" class="space-y-3" data-testid="apply-choose">
      <template v-if="covering.length">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('applications.apply.covering') }}</h3>
        <ul class="apply-list divide-y divide-border rounded-lg border border-border">
          <li v-for="row in covering" :key="row.id">
            <label class="apply-row">
              <input type="checkbox" class="h-4 w-4 shrink-0 accent-[var(--app-primary)]" :checked="chosen.has(row.id)" @change="toggle(row.id, ($event.target as HTMLInputElement).checked)">
              <span class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-white" :class="row.kind.dot" aria-hidden="true">
                <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path :d="row.kind.icon" /></svg>
              </span>
              <span class="min-w-0 flex-1">
                <span class="block truncate text-sm font-medium text-foreground" dir="auto">{{ row.title }}</span>
                <span class="block truncate text-xs text-muted-foreground">{{ row.detail }}</span>
                <BloomSteps class="mt-1" size="sm" :earned="row.level" :aim="row.aim" />
                <span v-if="previews[row.id] && !previews[row.id]!.acceptable" class="block text-xs text-error">
                  {{ t('applications.apply.cannotSend', { verdict: t(verdictOf(previews[row.id]!.decision).key) }) }}
                </span>
              </span>
            </label>
          </li>
        </ul>
      </template>
      <div v-else class="apply-plain rounded-lg border border-dashed border-border">
        <EmptyState illustration="award" compact :title="t('applications.apply.noCovering.title')" :description="t('applications.apply.noCovering.body')" />
      </div>
      <template v-if="others.length">
        <h3 class="pt-1 text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('applications.apply.others') }}</h3>
        <ul class="apply-list divide-y divide-border rounded-lg border border-border">
          <li v-for="row in others" :key="row.id">
            <label class="apply-row">
              <input type="checkbox" class="h-4 w-4 shrink-0 accent-[var(--app-primary)]" :checked="chosen.has(row.id)" @change="toggle(row.id, ($event.target as HTMLInputElement).checked)">
              <span class="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-white" :class="row.kind.dot" aria-hidden="true">
                <svg viewBox="0 0 24 24" class="h-4 w-4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path :d="row.kind.icon" /></svg>
              </span>
              <span class="min-w-0 flex-1">
                <span class="block truncate text-sm font-medium text-foreground" dir="auto">{{ row.title }}</span>
                <span class="block truncate text-xs text-muted-foreground">{{ row.detail }}</span>
                <span v-if="previews[row.id] && !previews[row.id]!.acceptable" class="block text-xs text-error">
                  {{ t('applications.apply.cannotSend', { verdict: t(verdictOf(previews[row.id]!.decision).key) }) }}
                </span>
              </span>
            </label>
          </li>
        </ul>
      </template>
      <label v-if="rows.length" class="flex items-center justify-between gap-3 text-sm">
        <span class="whitespace-nowrap text-foreground">{{ t('applications.apply.shareFor') }}</span>
        <select v-model.number="shareDays" class="input w-auto min-h-11">
          <option v-for="days in SHARE_DAYS" :key="days" :value="days">{{ t('applications.apply.days', { count: days }, days) }}</option>
        </select>
      </label>
    </div>

    <!-- Step 3: exactly what the reviewer receives. -->
    <div v-else-if="step === 'preview' && view" class="space-y-4" data-testid="apply-employer-view">
      <AppAlert variant="info">{{ t('applications.apply.hidden') }}</AppAlert>
      <section class="space-y-2">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ t('applications.apply.answers') }}</h3>
        <dl class="apply-plain space-y-2 rounded-lg border border-border p-3 text-sm">
          <div><dt class="text-xs text-muted-foreground">{{ t('applications.apply.nameLabel') }}</dt><dd class="text-foreground" dir="auto">{{ view.display_name }}</dd></div>
          <div><dt class="text-xs text-muted-foreground">{{ t('applications.apply.emailLabel') }}</dt><dd class="break-all text-foreground" dir="ltr">{{ view.email }}</dd></div>
          <div v-if="view.summary"><dt class="text-xs text-muted-foreground">{{ t('applications.apply.summaryLabel') }}</dt><dd class="whitespace-pre-wrap text-foreground" dir="auto">{{ view.summary }}</dd></div>
          <div v-for="a in view.answers" :key="a.label">
            <dt class="text-xs text-muted-foreground" dir="auto">{{ a.label }}</dt>
            <dd class="whitespace-pre-wrap text-foreground" dir="auto">{{ a.answer === 'yes' ? t('applications.apply.yes') : a.answer === 'no' ? t('applications.apply.no') : a.answer }}</dd>
          </div>
        </dl>
      </section>
      <section class="space-y-2">
        <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground">
          {{ view.shares.length ? t('applications.apply.credentialsHeading', { count: view.shares.length, days: view.share_days }) : t('applications.apply.noCredentialsHeading') }}
        </h3>
        <ul v-if="view.shares.length" class="apply-list divide-y divide-border rounded-lg border border-border">
          <li v-for="share in view.shares" :key="share.id" class="flex items-start gap-3 p-3">
            <span class="verdict-symbol mt-0.5" :class="verdictOf(share.decision).tone" aria-hidden="true">{{ verdictOf(share.decision).symbol }}</span>
            <span class="min-w-0 flex-1">
              <span class="block text-sm font-medium text-foreground" dir="auto">{{ rowOf(share.credential_id)?.title ?? share.credential_id }}</span>
              <span class="block text-xs text-muted-foreground">{{ t(verdictOf(share.decision).key) }} · {{ t('applications.apply.reads', { fields: readsOf(share.credential_id) }) }}</span>
            </span>
          </li>
        </ul>
      </section>
      <p class="text-xs text-muted-foreground">{{ t('applications.apply.deviceOnly') }}</p>
    </div>

    <!-- A guardian has been asked. -->
    <GuardianAnswer v-else-if="step === 'waiting' && detail" :application="detail.application" @cancelled="followGuardian" />

    <!-- Receipt. -->
    <div v-else-if="step === 'receipt' && submitted" class="space-y-4 text-center" data-testid="apply-receipt">
      <span class="mx-auto flex h-12 w-12 items-center justify-center rounded-full bg-emerald-500/15 text-emerald-800 dark:text-emerald-400" aria-hidden="true">
        <svg class="h-6 w-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"><path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" /></svg>
      </span>
      <div>
        <p class="text-sm text-muted-foreground">{{ t('applications.apply.receipt') }}</p>
        <p class="font-mono text-base font-semibold tracking-wide text-foreground" dir="ltr">{{ submitted.receipt_id }}</p>
      </div>
      <dl class="grid grid-cols-2 gap-2 text-start text-sm">
        <div class="rounded-lg bg-muted/40 px-3 py-2"><dt class="text-xs text-muted-foreground">{{ t('applications.apply.sent') }}</dt><dd class="font-medium text-foreground">{{ when(submitted.submitted_at) }}</dd></div>
        <div class="rounded-lg bg-muted/40 px-3 py-2"><dt class="text-xs text-muted-foreground">{{ t('applications.apply.stage') }}</dt><dd class="font-medium text-foreground" dir="auto">{{ submitted.public_stage_label ?? t('applications.state.submitted') }}</dd></div>
      </dl>
      <p class="text-xs text-muted-foreground">{{ t('applications.apply.livesHere') }}</p>
    </div>

    <p v-if="failure" role="alert" class="mt-3 text-sm text-error">{{ t(`applications.errors.${failure}`) }}</p>

    <template v-if="step !== 'loading'" #footer>
      <div class="sheet-actions flex justify-end gap-2">
        <template v-if="step === 'backup'">
          <AppButton class="max-md:min-h-11" variant="ghost" @click="close">{{ t('applications.apply.backup.later') }}</AppButton>
          <AppButton class="max-md:min-h-11" @click="backUp">{{ t('applications.apply.backup.now') }}</AppButton>
        </template>
        <template v-else-if="step === 'apply'">
          <AppButton class="max-md:min-h-11" variant="ghost" @click="close">{{ t('common.actions.cancel') }}</AppButton>
          <AppButton class="max-md:min-h-11" :loading="busy" :disabled="!contactValid || !answersValid" @click="toChoose">{{ t('applications.apply.next') }}</AppButton>
        </template>
        <template v-else-if="step === 'choose'">
          <AppButton class="max-md:min-h-11" variant="ghost" :disabled="busy" @click="step = 'apply'">{{ t('applications.apply.back') }}</AppButton>
          <AppButton class="max-md:min-h-11" :loading="busy" @click="toPreview">
            {{ chosen.size ? t('applications.apply.previewChosen', { count: chosen.size }) : t('applications.apply.applyWithout') }}
          </AppButton>
        </template>
        <template v-else-if="step === 'preview'">
          <AppButton class="max-md:min-h-11" variant="ghost" :disabled="busy" @click="step = 'choose'">{{ t('applications.apply.back') }}</AppButton>
          <AppButton class="max-md:min-h-11" :loading="busy" @click="send">
            {{ !isMinor ? t('applications.apply.send')
              : severalGuardians ? t('organisations.requests.access.askSeveral')
                : t('organisations.requests.access.ask', { guardian: guardianName ?? t('guardian.requests.yourGuardian') }) }}
          </AppButton>
        </template>
        <AppButton v-else-if="step === 'waiting'" class="max-md:min-h-11" @click="close">{{ t('applications.apply.done') }}</AppButton>
        <template v-else>
          <AppButton class="max-md:min-h-11" variant="ghost" @click="close">{{ t('applications.apply.done') }}</AppButton>
          <AppButton class="max-md:min-h-11" @click="openApplication">{{ t('applications.apply.open') }}</AppButton>
        </template>
      </div>
    </template>
  </AppModal>
</template>

<style scoped>
.apply-row { display: flex; min-height: 2.75rem; cursor: pointer; align-items: center; gap: 0.75rem; padding: 0.75rem; }
.apply-row:hover { background: color-mix(in srgb, var(--app-muted) 40%, transparent); }
.verdict-symbol { display: inline-grid; place-items: center; width: 1.25rem; height: 1.25rem; flex-shrink: 0; border-radius: 9999px; font-size: 0.75rem; line-height: 1; color: var(--verdict-on); background: var(--verdict); }
.verdict-valid { --verdict: var(--app-success); --verdict-on: var(--app-success-foreground); }
.verdict-not-valid { --verdict: var(--app-error); --verdict-on: var(--app-error-foreground); }
.verdict-pending { --verdict: var(--app-warning); --verdict-on: var(--app-warning-foreground); }
/* Phone: the sheet is the one container; lists keep their row dividers only. */
@media (max-width: 767px) {
  .apply-list { border-inline-width: 0; border-radius: 0; }
  .apply-list .apply-row, .apply-list > li { padding-inline: 0; }
  .apply-plain { border-width: 0; border-radius: 0; background: transparent; padding-inline: 0; }
}
@media (max-width: 700px) {
  .sheet-actions { flex-direction: column-reverse; }
  .sheet-actions > * { width: 100%; min-height: 44px; }
}
</style>
