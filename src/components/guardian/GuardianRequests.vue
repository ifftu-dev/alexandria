<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch, type DeepReadonly } from 'vue'
import { useI18n } from 'vue-i18n'
import { ConfirmDialog } from '@/components/ui'
import VerificationBadge from '@/components/opportunities/VerificationBadge.vue'
import { useGuardian } from '@/composables/useGuardian'
import { useGuardianApprovals } from '@/composables/useGuardianApprovals'
import { useSettleIn } from '@/composables/useMotion'
import { formatDateTime } from '@/utils/formatDateTime'
import { bloomName, bloomRank } from '@/utils/bloom'
import { verdictOf } from '@/utils/credentialVerdict'
import type { GuardianAnswer, GuardianWardRequest as WardRequest } from '@/types'

type GuardianWardRequest = DeepReadonly<WardRequest>

/**
 * Everything one child asked this guardian to allow: a remote AI model, a
 * record store, an organisation grant, an application. Waiting requests are cards with
 * Allow and Don't allow; answered ones collapse to one line, and an allowed
 * one keeps a Withdraw link (confirmed first). A decline is final: the
 * child asks again. Answers reach the child's device at the next guardian
 * sync, which is tried straight away.
 */
const props = defineProps<{
  linkId: string
  wardName: string
  /** A request the page was opened for: it scrolls into view and takes focus once. */
  focusRequest?: string | null
}>()
const { t, locale } = useI18n()
const { syncNow } = useGuardian()
const approvals = useGuardianApprovals()
const busy = ref<string | null>(null)
const error = ref('')
const withdrawing = ref<GuardianWardRequest | null>(null)

const mine = computed(() => approvals.fromChildren.value.filter((r) => r.link_id === props.linkId))
const waiting = computed(() => mine.value.filter((r) => r.status === 'pending'))
const answered = computed(() =>
  mine.value
    .filter((r) => r.status !== 'pending')
    .slice()
    .sort((a, b) => (b.decided_at ?? b.received_at).localeCompare(a.decided_at ?? a.received_at)),
)

const when = (iso: string | null) => formatDateTime(iso, locale.value)
const ward = computed(() => props.wardName)

const rows = new Map<string, Element>()
function rowRef(id: string, el: unknown) {
  if (el instanceof Element) rows.set(id, el)
  else rows.delete(id)
}
const settleRow = useSettleIn()

function host(endpoint: string) {
  try {
    return new URL(endpoint).host
  } catch {
    return endpoint
  }
}

/** What the request is about, in one line: the answered row's title. */
function title(r: GuardianWardRequest): string {
  const p = r.payload
  if (p.kind === 'ai_connection') return t('guardian.requests.item.ai_connection', { name: p.connection_name })
  if (p.kind === 'record_destination') return t('guardian.requests.item.record_destination', { store: p.endpoint })
  if (p.kind === 'application') return t('guardian.requests.item.application', { org: p.organisation, title: p.title })
  return t('guardian.requests.item.org_grant', { org: p.organisation })
}

function ask(r: GuardianWardRequest): string {
  const p = r.payload
  if (p.kind === 'org_grant' || p.kind === 'application') return t(`guardian.requests.ask.${p.kind}`, { org: p.organisation })
  return t(`guardian.requests.ask.${p.kind}`)
}

type ApplicationAsk = Extract<GuardianWardRequest['payload'], { kind: 'application' }>

function pay(p: ApplicationAsk): string {
  const basis = p.pay_basis ? t(`opportunities.page.payBasis.${p.pay_basis}`) : ''
  if (basis && p.pay_range) return t('opportunities.page.payWithBasis', { basis, range: p.pay_range })
  return basis || p.pay_range || t('opportunities.page.payNotStated')
}

/** What the employer receives, as the learner's own preview shows it. */
function sent(p: ApplicationAsk): { label: string; answer: string; dir?: 'ltr' }[] {
  const words = (answer: string) =>
    answer === 'yes' ? t('applications.apply.yes') : answer === 'no' ? t('applications.apply.no') : answer
  return [
    { label: t('applications.apply.nameLabel'), answer: p.display_name },
    { label: t('applications.apply.emailLabel'), answer: p.email, dir: 'ltr' },
    ...(p.summary ? [{ label: t('applications.apply.summaryLabel'), answer: p.summary }] : []),
    ...p.answers.map((a) => ({ label: a.label, answer: words(a.answer) })),
  ]
}

function identifierLine(identifier: string, org: string | null, homePage: string | null): string {
  if (identifier === 'real_did') return t('guardian.requests.identifier.realDid', { ward: ward.value })
  if (identifier === 'proposed') return t('guardian.requests.identifier.proposed', { org: org ?? '', homePage: homePage ?? '' })
  return org ? t('guardian.requests.identifier.pairwiseOrg', { org }) : t('guardian.requests.identifier.pairwise')
}

function statusLine(r: GuardianWardRequest): string {
  const params = { title: title(r), guardian: r.by_name ?? t('guardian.requests.yourGuardian'), ward: ward.value }
  switch (r.status) {
    case 'approved': return t(r.by_other ? 'guardian.requests.status.allowedBy' : 'guardian.requests.status.allowed', params)
    case 'declined': return t(r.by_other ? 'guardian.requests.status.declinedBy' : 'guardian.requests.status.declined', params)
    case 'withdrawn': return t(r.by_other ? 'guardian.requests.status.withdrawnBy' : 'guardian.requests.status.withdrawnByYou', params)
    case 'cancelled': return t('guardian.requests.status.cancelled', params)
    default: return t('guardian.requests.status.expired', params)
  }
}

/** This guardian's own answer that the child's device has not heard yet. */
const undelivered = (r: GuardianWardRequest) =>
  !r.delivered && !r.by_other && (r.status === 'approved' || r.status === 'declined' || r.status === 'withdrawn')

const withdrawTitle = computed(() => {
  const p = withdrawing.value?.payload
  if (!p) return ''
  if (p.kind === 'ai_connection') return t('guardian.requests.withdrawTitle.ai_connection', { connection: p.connection_name })
  if (p.kind === 'record_destination') return t('guardian.requests.withdrawTitle.record_destination', { store: p.endpoint })
  return t(`guardian.requests.withdrawTitle.${p.kind}`, { org: p.organisation })
})
const withdrawMessage = computed(() => {
  const p = withdrawing.value?.payload
  if (!p) return ''
  const org = p.kind === 'org_grant' || p.kind === 'application' ? p.organisation : ''
  return t(`guardian.requests.withdrawMessage.${p.kind}`, { ward: ward.value, org })
})

async function answer(r: GuardianWardRequest, reply: GuardianAnswer) {
  busy.value = r.id
  error.value = ''
  try {
    await approvals.answer(r, reply)
    await nextTick()
    settleRow(rows.get(r.id))
    // Deliver now if the child is reachable; otherwise the next sync will.
    void syncNow().then(() => approvals.refreshFromChildren()).catch(() => {})
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = null
  }
}

async function confirmWithdraw() {
  const target = withdrawing.value
  if (!target) return
  await answer(target, 'withdraw')
  withdrawing.value = null
}

let arrivedAt: string | null = null
async function goToRequest() {
  const id = props.focusRequest
  if (!id || id === arrivedAt) return
  await nextTick()
  const row = rows.get(id)
  if (!(row instanceof HTMLElement) || id === arrivedAt) return
  arrivedAt = id
  row.scrollIntoView({ block: 'center' })
  row.focus({ preventScroll: true })
}
// The list may already be here, or arrive with the refresh below.
watch([() => props.focusRequest, mine], goToRequest)

onMounted(() => {
  void goToRequest()
  void approvals.refreshFromChildren()
})
</script>

<template>
  <div class="rounded-xl border border-border bg-card p-5" data-testid="guardian-requests">
    <h2 class="text-sm font-semibold text-foreground">{{ t('guardian.requests.title') }}</h2>
    <p class="mt-1 text-xs text-muted-foreground">{{ t('guardian.requests.intro', { ward }) }}</p>
    <p v-if="error" class="mt-2 text-xs text-error" role="alert">{{ error }}</p>
    <p v-if="!mine.length" class="mt-3 text-sm text-muted-foreground">{{ t('guardian.requests.none') }}</p>

    <template v-if="waiting.length">
      <p class="mt-4 text-xs font-medium text-muted-foreground">{{ t('guardian.requests.waiting', { count: waiting.length }) }}</p>
      <ul class="mt-2 space-y-2">
        <li v-for="r in waiting" :key="r.id" :ref="(el) => rowRef(r.id, el)" tabindex="-1" class="request-row" data-guardian-request>
          <section class="act" :aria-label="ask(r)">
            <div class="act-head">
              <span class="act-ic" aria-hidden="true">
                <svg v-if="r.payload.kind === 'ai_connection'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M12 3l1.8 4.6L18.5 9l-4.7 1.5L12 15l-1.8-4.5L5.5 9l4.7-1.4z" /><path d="M18 15l.8 2 2 .8-2 .7-.8 2-.7-2-2-.7 2-.8z" /></svg>
                <svg v-else-if="r.payload.kind === 'record_destination'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><ellipse cx="12" cy="6" rx="7" ry="2.5" /><path d="M5 6v6c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5V6M5 12v6c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5v-6" /></svg>
                <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"><path d="M4 21V8l8-5 8 5v13" /><path d="M9 21v-6h6v6M4 21h16" /></svg>
              </span>
              <div class="min-w-0 flex-1">
                <p class="act-asking">{{ t('guardian.requests.asking', { ward }) }}</p>
                <p class="act-ask">{{ ask(r) }}</p>
              </div>
            </div>

            <div class="act-body">
              <template v-if="r.payload.kind === 'ai_connection'">
                <p class="act-title">{{ r.payload.connection_name }}</p>
                <ul class="mt-1 grid gap-0.5">
                  <li>{{ host(r.payload.endpoint) }} · {{ r.payload.model }}</li>
                  <li>{{ t('guardian.requests.ai.where') }}</li>
                </ul>
                <p class="mt-1.5 text-xs">{{ t('guardian.requests.asked', { date: when(r.requested_at) }) }}</p>
              </template>

              <template v-else-if="r.payload.kind === 'record_destination'">
                <p class="act-title break-all">{{ r.payload.endpoint }}</p>
                <ul class="mt-1 grid gap-0.5">
                  <li>{{ r.payload.location === 'remote' ? t('guardian.requests.dest.internet') : t('guardian.requests.dest.private', { ward }) }}</li>
                  <li>{{ t('guardian.requests.courses', { courses: r.payload.course_titles.join(', ') }) }}</li>
                  <li>{{ r.payload.include_interactions ? t('guardian.requests.responses') : t('guardian.requests.resultsOnly') }}</li>
                  <li>{{ identifierLine(r.payload.identifier, null, null) }}</li>
                  <li class="text-foreground">{{ t('guardian.requests.dest.cannotRecall') }}</li>
                </ul>
                <p class="mt-1.5 text-xs">{{ t('guardian.requests.asked', { date: when(r.requested_at) }) }}</p>
              </template>

              <template v-else-if="r.payload.kind === 'application'">
                <p class="act-title" dir="auto">{{ r.payload.title }}</p>
                <p class="flex flex-wrap items-center gap-1.5">
                  <bdi>{{ r.payload.organisation }}</bdi>
                  <VerificationBadge :level="r.payload.verification_level" />
                  <bdi v-if="r.payload.domain" class="text-xs">{{ r.payload.domain }}</bdi>
                </p>
                <p class="mt-1" dir="auto">{{ pay(r.payload) }}</p>
                <p class="mt-1.5 font-medium text-foreground">{{ t('applications.apply.titles.preview', { org: r.payload.organisation }) }}</p>
                <dl class="mt-1 grid gap-1" data-testid="guardian-application-answers">
                  <div v-for="(line, index) in sent(r.payload)" :key="index">
                    <dt class="text-xs" dir="auto">{{ line.label }}</dt>
                    <dd class="whitespace-pre-wrap break-words text-foreground" :dir="line.dir ?? 'auto'">{{ line.answer }}</dd>
                  </div>
                </dl>
                <p class="mt-1.5 font-medium text-foreground">
                  {{ r.payload.credentials.length
                    ? t('applications.apply.credentialsHeading', { count: r.payload.credentials.length, days: r.payload.share_days })
                    : t('applications.apply.noCredentialsHeading') }}
                </p>
                <ul v-if="r.payload.credentials.length" class="mt-1 grid gap-0.5">
                  <li v-for="c in r.payload.credentials" :key="c.credential_id" data-testid="guardian-application-credential">
                    <bdi class="text-foreground">{{ c.name }}</bdi> · <span aria-hidden="true">{{ verdictOf(c.decision).symbol }}</span> {{ t(verdictOf(c.decision).key) }}
                  </li>
                </ul>
                <p class="mt-1.5 text-xs">
                  {{ r.expires_at
                    ? t('guardian.requests.grant.expires', { when: when(r.expires_at), date: when(r.requested_at) })
                    : t('guardian.requests.asked', { date: when(r.requested_at) }) }}
                </p>
              </template>

              <template v-else>
                <p class="act-title">{{ r.payload.organisation }}</p>
                <p class="text-xs text-success-text">{{ t('organisations.badge.verified', { domain: r.payload.domain }) }}</p>
                <p class="mt-1.5">{{ t('organisations.requests.access.purpose', { purpose: r.payload.purpose }) }}</p>
                <template v-if="r.payload.skills.length">
                  <p class="mt-1.5 font-medium text-foreground">{{ t('guardian.requests.grant.skills') }}</p>
                  <ul class="mt-1 flex flex-wrap gap-1.5">
                    <li v-for="s in r.payload.skills" :key="s.name" class="rounded-full border border-border bg-muted px-2 py-0.5 text-xs text-foreground">
                      {{ s.name }}<span v-if="s.bloom_level" class="ms-1 opacity-70">{{ t(`common.bloom.${bloomName(bloomRank(s.bloom_level))}`) }}</span>
                    </li>
                  </ul>
                  <p class="mt-1">{{ r.payload.keep_in_sync ? t('guardian.requests.grant.sync') : t('guardian.requests.grant.once') }}</p>
                </template>
                <template v-if="r.payload.records">
                  <p class="mt-1.5 font-medium text-foreground">{{ t('guardian.requests.grant.records') }}</p>
                  <ul class="mt-1 grid gap-0.5">
                    <li>{{ t('guardian.requests.courses', { courses: r.payload.records.course_titles.join(', ') }) }}</li>
                    <li>{{ r.payload.records.include_interactions ? t('guardian.requests.responses') : t('guardian.requests.resultsOnly') }}</li>
                    <li>{{ identifierLine(r.payload.records.identifier, r.payload.organisation, r.payload.records.proposed_home_page) }}</li>
                    <li>{{ t('guardian.requests.grant.knows', { org: r.payload.organisation, ward }) }}</li>
                    <li class="text-foreground">{{ t('guardian.requests.grant.revoke', { org: r.payload.organisation }) }}</li>
                  </ul>
                </template>
                <p class="mt-1.5 text-xs">
                  {{ r.expires_at
                    ? t('guardian.requests.grant.expires', { when: when(r.expires_at), date: when(r.requested_at) })
                    : t('guardian.requests.asked', { date: when(r.requested_at) }) }}
                </p>
              </template>
            </div>

            <div class="act-foot">
              <button type="button" class="act-allow" :disabled="busy === r.id" data-testid="guardian-request-allow" @click="answer(r, 'allow')">
                {{ t('chat.actions.allow') }}
              </button>
              <button type="button" class="act-deny" :disabled="busy === r.id" data-testid="guardian-request-decline" @click="answer(r, 'decline')">
                {{ t('chat.actions.decline') }}
              </button>
              <span class="act-promise">{{ r.payload.kind === 'ai_connection' ? t('guardian.requests.promiseAi') : t('guardian.requests.promise') }}</span>
            </div>
          </section>
        </li>
      </ul>
    </template>

    <template v-if="answered.length">
      <p class="mt-4 text-xs font-medium text-muted-foreground">{{ t('guardian.requests.answered') }}</p>
      <ul class="mt-1 divide-y divide-border">
        <li v-for="r in answered" :key="r.id" :ref="(el) => rowRef(r.id, el)" tabindex="-1" class="request-row py-2" data-guardian-request>
          <p class="act-record" :class="r.status === 'approved' ? 'text-success-text' : 'text-muted-foreground'">
            <svg v-if="r.status === 'approved'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12l5 5L20 7" /></svg>
            <svg v-else-if="r.status === 'declined'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="8.5" /><path d="M6 18L18 6" /></svg>
            <svg v-else-if="r.status === 'expired'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M7 3h10M7 21h10M8 3c0 5 8 5 8 9s-8 4-8 9M16 3c0 5-8 5-8 9s8 4 8 9" /></svg>
            <svg v-else viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 14L4 9l5-5" /><path d="M4 9h10a6 6 0 0 1 0 12h-3" /></svg>
            <span class="min-w-0 flex-1 break-words">
              {{ statusLine(r) }}<template v-if="undelivered(r)"> · <span class="text-muted-foreground">{{ t('guardian.requests.notDelivered', { ward }) }}</span></template>
            </span>
            <button
              v-if="r.status === 'approved'"
              type="button"
              class="act-link shrink-0 text-foreground"
              :disabled="busy === r.id"
              data-testid="guardian-request-withdraw"
              @click="withdrawing = r"
            >
              {{ t('guardian.requests.withdraw') }}
            </button>
          </p>
        </li>
      </ul>
    </template>

    <ConfirmDialog
      :open="withdrawing !== null"
      :title="withdrawTitle"
      :message="withdrawMessage"
      :confirm-label="t('guardian.requests.withdrawConfirm')"
      confirm-variant="danger"
      :loading="busy !== null"
      @confirm="confirmWithdraw"
      @cancel="withdrawing = null"
    />
  </div>
</template>

<style scoped>
.request-row { border-radius: 0.875rem; }
.request-row:focus { outline: 2px solid var(--app-ring); outline-offset: 2px; }
.act { border-radius: 0.875rem; border: 1px solid color-mix(in srgb, var(--app-primary) 22%, var(--app-border)); background: color-mix(in srgb, var(--app-primary) 4%, var(--app-background)); font-size: 0.8125rem; color: var(--app-muted-foreground); }
.act-head { display: flex; align-items: flex-start; gap: 0.625rem; padding: 0.75rem 0.875rem 0.25rem; }
.act-ic { display: grid; flex: none; place-items: center; width: 1.75rem; height: 1.75rem; border-radius: 0.5rem; background: color-mix(in srgb, var(--app-primary) 12%, transparent); color: var(--app-primary-ink); }
.act-ic svg { width: 0.9375rem; height: 0.9375rem; }
.act-asking { font-size: 0.75rem; color: var(--app-muted-foreground); }
.act-ask { font-weight: 600; color: var(--app-foreground); line-height: 1.35; }
.act-body { padding: 0.25rem 0.875rem 0.5rem 3.25rem; }
.act-title { font-weight: 500; color: var(--app-foreground); margin-bottom: 0.125rem; }
.act-foot { display: flex; flex-wrap: wrap; align-items: center; gap: 0.375rem; padding: 0.5rem 0.875rem 0.75rem 3.25rem; }
.act-allow { border-radius: 999px; padding: 0.3rem 0.9rem; font-weight: 600; background: var(--app-primary); color: var(--app-primary-foreground); }
.act-deny { border-radius: 999px; padding: 0.3rem 0.8rem; font-weight: 500; color: var(--app-foreground); background: color-mix(in srgb, var(--app-foreground) 7%, transparent); }
.act-allow:disabled, .act-deny:disabled { opacity: 0.5; cursor: not-allowed; }
.act-allow:not(:disabled):hover { filter: brightness(1.08); }
.act-deny:not(:disabled):hover { background: color-mix(in srgb, var(--app-foreground) 11%, transparent); }
.act-promise { margin-inline-start: auto; font-size: 0.75rem; }
.act-link { text-decoration: underline; text-underline-offset: 2px; }
.act-link:hover { color: var(--app-foreground); }
.act-record { display: flex; align-items: flex-start; gap: 0.375rem; font-size: 0.75rem; }
.act-record svg { width: 0.8125rem; height: 0.8125rem; flex: none; margin-top: 0.15rem; }
@media (width < 48rem), (pointer: coarse) {
  .act-allow, .act-deny { min-height: 2.75rem; }
}
@media (max-width: 420px) {
  .act-body, .act-foot { padding-inline-start: 0.875rem; }
  .act-promise { margin-inline-start: 0; width: 100%; }
}
</style>
