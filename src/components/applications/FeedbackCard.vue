<script setup lang="ts">
/**
 * The employer's feedback duty on the application page: not owed before an
 * interview, due by a date counted in working days, overdue, or received.
 * Received feedback shows each skill on the Bloom step bar (earned = the
 * level the panel saw, aim = the level asked), the derived result and the
 * employer's sentence as written. "Signed by" appears only when this device
 * checked the organisation's signature.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import type { InterviewFeedback } from '@/types'

const props = defineProps<{
  feedback: InterviewFeedback | null
  org: string
  skillName: (id: string) => string
  /** The opening's skill is in this device's skill graph. */
  knownSkill: (id: string) => boolean
}>()
defineEmits<{ plan: [] }>()

const { t, locale } = useI18n()
const state = computed(() => props.feedback?.state ?? 'not_owed')

const RESULT = {
  met: 'bg-emerald-500/15 text-success-text',
  partly: 'badge-warning',
  not_shown: 'badge-secondary',
} as const

function day(iso: string | null | undefined, style: 'short' | 'long' = 'short'): string {
  if (!iso) return ''
  const at = new Date(iso)
  if (Number.isNaN(at.getTime())) return ''
  return new Intl.DateTimeFormat(locale.value, style === 'long'
    ? { weekday: 'short', day: 'numeric', month: 'short' }
    : { day: 'numeric', month: 'short' }).format(at)
}

/** What the device could say about the signature, when it is not verified. */
const signatureLine = computed(() => {
  switch (props.feedback?.signature) {
    case 'failed': return t('hiring.feedback.signatureFailed')
    case 'unchecked': return t('hiring.feedback.signatureUnchecked')
    case 'unconfirmed': return t('hiring.feedback.signatureUnconfirmed', { org: props.org })
    default: return t('hiring.feedback.notSigned', { org: props.org })
  }
})

const due = computed(() => props.feedback?.due_at ? new Date(props.feedback.due_at) : null)
const dueMonth = computed(() => due.value ? new Intl.DateTimeFormat(locale.value, { month: 'short' }).format(due.value) : '')
const dueDay = computed(() => due.value ? new Intl.DateTimeFormat(locale.value, { day: 'numeric' }).format(due.value) : '')

/** "5 working days (India)": the invitation's working days and the employer's country. */
const rule = computed(() => {
  const days = props.feedback?.working_days ?? 5
  const code = props.feedback?.country
  if (!code) return t('hiring.feedback.ruleWeekends', { count: days }, days)
  let country = code
  try { country = new Intl.DisplayNames([locale.value], { type: 'region' }).of(code) ?? code } catch { /* keep the code */ }
  return t('hiring.feedback.rule', { count: days, country }, days)
})
</script>

<template>
  <section class="card fb-section p-4 md:p-5" data-testid="feedback-card" :data-state="state">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <h2 class="text-base font-semibold text-foreground">{{ t('hiring.feedback.title') }}</h2>
      <span v-if="state === 'sent' && feedback!.signature === 'verified'" class="inline-flex items-center gap-1 text-xs text-muted-foreground" data-testid="feedback-signed"
        :title="t('hiring.feedback.checkedAgainst', { domain: feedback!.signed_domain ?? '' })">
        <svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z" /></svg>
        <bdi>{{ t('hiring.feedback.signedBy', { name: feedback!.signed_by, date: day(feedback!.sent_at) }) }}</bdi>
      </span>
      <span v-else-if="state === 'sent'" class="text-xs text-muted-foreground" data-testid="feedback-unsigned">
        {{ signatureLine }}
        · {{ day(feedback!.sent_at) }}
      </span>
    </div>

    <p v-if="state === 'not_owed'" class="mt-2 text-sm text-muted-foreground">{{ t('hiring.feedback.notOwed', { org }) }}</p>

    <div v-else-if="state === 'due'" class="mt-3 flex items-center gap-3">
      <span class="flex h-10 w-10 shrink-0 flex-col items-center justify-center rounded-lg bg-primary/10 text-primary-text" aria-hidden="true">
        <span class="text-[0.6rem] font-semibold uppercase leading-none">{{ dueMonth }}</span><span class="text-base font-bold leading-tight">{{ dueDay }}</span>
      </span>
      <div class="min-w-0">
        <p class="text-sm font-medium text-foreground">{{ t('hiring.feedback.dueBy', { date: day(feedback!.due_at, 'long') }) }}</p>
        <p class="text-xs text-muted-foreground">{{ rule }}</p>
      </div>
    </div>

    <div v-else-if="state === 'overdue'" class="mt-3 flex items-center gap-3">
      <span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-warning/15 text-warning-text" aria-hidden="true">
        <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M12 8v4l3 3m6-3a9 9 0 11-18 0 9 9 0 0118 0z" /></svg>
      </span>
      <div class="min-w-0">
        <p class="text-sm font-medium text-warning-text">{{ t('hiring.feedback.overdue') }}</p>
        <p class="text-xs text-muted-foreground">{{ t('hiring.feedback.overdueBody', { date: day(feedback!.due_at), rule, org }) }}</p>
      </div>
    </div>

    <template v-else>
      <ul class="fb-list mt-3 divide-y divide-border/70 rounded-xl border border-border">
        <li v-for="item in feedback!.criteria" :key="item.skill_id" class="space-y-1 px-3 py-2.5" data-testid="feedback-criterion">
          <div class="flex items-center justify-between gap-2">
            <span class="min-w-0 text-sm font-medium text-foreground" dir="auto">
              {{ knownSkill(item.skill_id) ? skillName(item.skill_id) : t('hiring.feedback.unknownSkill') }}
              <span v-if="!knownSkill(item.skill_id)" class="font-mono text-xs text-muted-foreground" dir="ltr">{{ item.skill_id }}</span>
            </span>
            <span class="badge shrink-0" :class="RESULT[item.result]">{{ t(`hiring.feedback.result.${item.result}`) }}</span>
          </div>
          <BloomSteps :earned="item.shown_level" :aim="item.asked_level" size="sm" />
          <p class="text-xs text-muted-foreground" dir="auto">{{ item.evidence }}</p>
        </li>
      </ul>
      <div class="mt-3 flex flex-wrap items-center gap-2">
        <AppButton class="max-md:min-h-11" size="sm" data-testid="make-plan" @click="$emit('plan')">{{ t('hiring.feedback.makePlan') }}</AppButton>
        <span class="text-xs text-muted-foreground">
          {{ feedback!.plan_made_at ? t('hiring.feedback.planMade', { date: day(feedback!.plan_made_at) }) : t('hiring.feedback.asWritten', { org }) }}
        </span>
      </div>
    </template>
  </section>
</template>

<style scoped>
/* Phone: one container level; the card becomes a plain section and the criteria list a plain list. */
@media (max-width: 767px) {
  .fb-section { border-width: 1px 0 0; border-radius: 0; background: transparent; box-shadow: none; padding: 1rem 0 0; }
  .fb-list { border-width: 0; border-radius: 0; }
  .fb-list > li { padding-inline: 0; }
}
</style>
