<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton, EmptyState } from '@/components/ui'
import DemoBanner from './DemoBanner.vue'
import KindIcon from './KindIcon.vue'
import ChangePreview from './ChangePreview.vue'
import { proposalTitle, useDemoGovernance } from './useDemoGovernance'
import type { DemoAssessmentOption, DemoChange, DemoProposal, DemoProposalDraft, DemoProposalKind, SkillInfo, SubjectFieldInfo, SubjectInfo } from '@/types'

const router = useRouter()
const { t, locale } = useI18n()
const { invoke } = useLocalApi()
const { view, failure, busy, load, propose } = useDemoGovernance()

const step = ref(1)
const kind = ref<DemoProposalKind | null>(null)
const adds = ref<'skill' | 'subject'>('skill')
const name = ref('')
const why = ref('')
const fields = ref<SubjectFieldInfo[]>([])
const subjects = ref<SubjectInfo[]>([])
const skills = ref<SkillInfo[]>([])
const fieldId = ref('')
const subjectId = ref('')
const prerequisiteId = ref('')
const assessments = ref<DemoAssessmentOption[]>([])
const bankId = ref('')
const toPercent = ref(70)

onMounted(async () => {
  await load()
  try {
    const [f, a] = await Promise.all([invoke<SubjectFieldInfo[]>('list_subject_fields'), invoke<DemoAssessmentOption[]>('demo_governance_assessments')])
    fields.value = f
    assessments.value = a
    fieldId.value = f[0]?.id ?? ''
    bankId.value = a[0]?.bank_id ?? ''
  } catch { /* the selects stay empty */ }
})
watch(fieldId, async id => {
  subjects.value = id ? await invoke<SubjectInfo[]>('list_subjects', { subjectFieldId: id }).catch(() => []) : []
  subjectId.value = subjects.value[0]?.id ?? ''
})
watch(subjectId, async id => {
  skills.value = id ? await invoke<SkillInfo[]>('list_skills', { subjectId: id }).catch(() => []) : []
  prerequisiteId.value = ''
})
const bank = computed(() => assessments.value.find(a => a.bank_id === bankId.value))
watch(bank, b => { if (b) toPercent.value = Math.min(95, Math.max(30, Math.round((b.pass_percent + 10) / 5) * 5)) })

const field = computed(() => fields.value.find(f => f.id === fieldId.value))
const subject = computed(() => subjects.value.find(s => s.id === subjectId.value))
const prerequisite = computed(() => skills.value.find(s => s.id === prerequisiteId.value))
const taken = computed(() => {
  const n = name.value.trim().toLowerCase()
  return !!n && (adds.value === 'skill' ? skills.value.some(s => s.name.toLowerCase() === n) : subjects.value.some(s => s.name.toLowerCase() === n))
})
const detailsReady = computed(() => {
  if (!why.value.trim()) return false
  if (kind.value === 'pass_mark') return !!bank.value && toPercent.value !== bank.value.pass_percent
  return name.value.trim().length >= 2 && !taken.value && (adds.value === 'subject' ? !!field.value : !!subject.value)
})

/** The change as the review step and preview show it. */
const change = computed<DemoChange>(() => kind.value === 'pass_mark'
  ? { assessment: bank.value?.label ?? '', field_icon: bank.value?.field_icon, from_percent: bank.value?.pass_percent ?? 0, to_percent: toPercent.value }
  : { adds: adds.value, name: name.value.trim(), field: field.value?.name ?? '', field_icon: field.value?.icon_emoji, subject: adds.value === 'skill' ? subject.value?.name : null, prerequisite: adds.value === 'skill' ? prerequisite.value?.name : null })
const preview = computed(() => ({ kind: kind.value ?? 'taxonomy', change: change.value } as DemoProposal))

const recent = computed(() => {
  const scores = bank.value?.recent_scores ?? []
  const at = (percent: number) => scores.filter(s => s * 100 >= percent).length
  return { total: scores.length, now: at(bank.value?.pass_percent ?? 0), then: at(toPercent.value) }
})
const direction = computed(() => (toPercent.value > (bank.value?.pass_percent ?? 0) ? 'harder' : toPercent.value < (bank.value?.pass_percent ?? 0) ? 'easier' : 'same'))

const dates = computed(() => {
  const now = Date.now()
  const fmt = (ms: number) => new Date(ms).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' })
  const opens = now + (view.value?.discussion_hours ?? 48) * 3600_000
  return { opens: fmt(opens), closes: fmt(opens + (view.value?.voting_hours ?? 72) * 3600_000) }
})

async function publish() {
  if (!kind.value) return
  const draft: DemoProposalDraft = kind.value === 'pass_mark'
    ? { kind: 'pass_mark', summary: why.value.trim(), bank_id: bankId.value, to_percent: toPercent.value }
    : { kind: 'taxonomy', summary: why.value.trim(), adds: adds.value, name: name.value.trim(), field_id: adds.value === 'subject' ? fieldId.value : null, subject_id: adds.value === 'skill' ? subjectId.value : null, prerequisite_id: adds.value === 'skill' && prerequisiteId.value ? prerequisiteId.value : null }
  try {
    const id = await propose(draft)
    await router.push(`/community/proposals/${id}`)
  } catch { /* failure is shown */ }
}
function next() {
  if (step.value < 3) step.value += 1
  else void publish()
}
const kinds = ['taxonomy', 'pass_mark'] as const
const stepKeys = ['type', 'details', 'review'] as const
</script>
<template>
  <div class="mx-auto max-w-3xl">
    <router-link to="/community" class="mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ $t('nav.primary.community') }}</router-link>
    <h1 class="text-xl font-bold sm:text-2xl">{{ $t('governance.new.title') }}</h1>
    <template v-if="view && view.active && view.member">
      <ol class="mt-3 flex items-center gap-2 text-xs" :aria-label="$t('governance.new.steps')">
        <template v-for="(s, i) in stepKeys" :key="s">
          <li class="flex items-center gap-1.5 font-medium" :aria-current="step === i + 1 ? 'step' : undefined" :class="step === i + 1 ? 'text-primary' : step > i + 1 ? 'text-foreground' : 'text-muted-foreground'"><span class="flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold" :class="step === i + 1 ? 'bg-primary text-primary-foreground' : step > i + 1 ? 'bg-success/15 text-green-700 dark:text-green-400' : 'bg-muted'">{{ step > i + 1 ? '✓' : i + 1 }}</span>{{ $t(`governance.new.step.${s}`) }}</li>
          <li v-if="i < 2" class="h-px min-w-4 flex-1 bg-border" aria-hidden="true" />
        </template>
      </ol>
      <DemoBanner compact class="my-4" :network="view.network_id" />
      <p v-if="failure" role="alert" class="mb-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>

      <div v-if="step === 1">
        <p class="mb-3 text-sm font-semibold">{{ $t('governance.new.whatChanges') }}</p>
        <div class="grid gap-3 sm:grid-cols-2" role="radiogroup" :aria-label="$t('governance.new.whatChanges')">
          <button v-for="k in kinds" :key="k" type="button" role="radio" :aria-checked="kind === k" class="flex flex-col rounded-xl border-2 bg-card p-4 text-start shadow-sm transition-colors sm:p-5" :class="kind === k ? 'border-primary' : 'border-transparent hover:border-border'" @click="kind = k">
            <span class="flex w-full items-start gap-3"><KindIcon :kind="k" /><span class="min-w-0 flex-1"><span class="block text-base font-semibold">{{ $t(`governance.new.kind.${k}`) }}</span><span class="mt-0.5 block text-sm text-muted-foreground">{{ $t(`governance.new.kind.${k}Body`) }}</span></span>
              <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full border-2" :class="kind === k ? 'border-primary bg-primary' : 'border-border'" aria-hidden="true"><span v-if="kind === k" class="h-2 w-2 rounded-full bg-primary-foreground" /></span></span>
            <span class="mt-4 hidden w-full items-center justify-center gap-2 rounded-lg bg-muted/50 px-3 py-5 text-sm sm:flex" aria-hidden="true">
              <template v-if="k === 'taxonomy'"><span class="rounded-md border border-border bg-card px-2 py-1 text-xs">{{ $t('governance.new.kind.sampleSkill') }}</span><span class="text-muted-foreground rtl:-scale-x-100">→</span><span class="rounded-md border-2 border-dashed border-green-600/50 bg-green-600/10 px-2 py-1 text-xs font-semibold text-green-700 dark:text-green-400">+ {{ $t('governance.new.kind.newSkill') }}</span></template>
              <template v-else><span class="text-xl font-bold tabular-nums text-muted-foreground line-through">60%</span><span class="text-muted-foreground rtl:-scale-x-100">→</span><span class="text-xl font-bold tabular-nums text-primary">70%</span></template>
            </span>
          </button>
        </div>
        <p class="mt-3 text-xs text-muted-foreground">{{ $t('governance.new.onlyTwo', { needed: view.needed, seats: view.seats }) }}</p>
      </div>

      <div v-else-if="step === 2 && kind === 'taxonomy'" class="space-y-5 rounded-xl bg-card p-4 shadow-sm sm:p-6">
        <div>
          <p class="mb-2 text-sm font-medium">{{ $t('governance.new.addA') }}</p>
          <div class="inline-flex rounded-full bg-muted/60 p-1 text-sm font-medium" role="radiogroup" :aria-label="$t('governance.new.addA')"><button v-for="w in ['skill', 'subject'] as const" :key="w" type="button" role="radio" :aria-checked="adds === w" class="rounded-full px-4 py-1.5" :class="adds === w ? 'bg-card shadow-sm' : 'text-muted-foreground'" @click="adds = w">{{ $t(`governance.new.adds.${w}`) }}</button></div>
        </div>
        <label class="block text-sm font-medium">{{ $t('governance.new.name') }}<input v-model="name" maxlength="80" class="input mt-1.5 w-full" /></label>
        <p v-if="taken" class="-mt-3 text-xs text-error">{{ $t('governance.errors.nameTaken') }}</p>
        <div class="grid gap-4" :class="adds === 'skill' ? 'sm:grid-cols-2' : ''">
          <label class="block text-sm font-medium">{{ $t('governance.new.field') }}<select v-model="fieldId" class="input mt-1.5 w-full"><option v-for="f in fields" :key="f.id" :value="f.id">{{ f.icon_emoji }} {{ f.name }}</option></select></label>
          <label v-if="adds === 'skill'" class="block text-sm font-medium">{{ $t('governance.new.subject') }}<select v-model="subjectId" class="input mt-1.5 w-full"><option v-for="s in subjects" :key="s.id" :value="s.id">{{ s.name }}</option></select></label>
        </div>
        <label v-if="adds === 'skill'" class="block text-sm font-medium">{{ $t('governance.new.after') }}<select v-model="prerequisiteId" class="input mt-1.5 w-full"><option value="">{{ $t('governance.new.noPrerequisite') }}</option><option v-for="s in skills" :key="s.id" :value="s.id">{{ s.name }}</option></select></label>
        <label class="block text-sm font-medium">{{ $t('governance.new.why') }}<textarea v-model="why" rows="3" maxlength="2000" :placeholder="$t('governance.new.whyPlaceholder')" class="input mt-1.5 w-full text-sm" /></label>
        <div v-if="name.trim()" class="rounded-lg bg-muted/40 p-3">
          <p class="mb-2 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">{{ $t('governance.new.preview') }}</p>
          <ChangePreview kind="taxonomy" :change="change" />
        </div>
      </div>

      <div v-else-if="step === 2" class="space-y-5 rounded-xl bg-card p-4 shadow-sm sm:p-6">
        <label class="block text-sm font-medium">{{ $t('governance.new.assessment') }}<select v-model="bankId" class="input mt-1.5 w-full"><option v-for="a in assessments" :key="a.bank_id" :value="a.bank_id">{{ a.field_icon }} {{ a.label }}</option></select></label>
        <div v-if="bank">
          <div class="flex items-end justify-between"><p class="text-sm font-medium">{{ $t('governance.new.newMark') }}</p><p class="text-xs text-muted-foreground">{{ $t('governance.new.nowMark', { percent: bank.pass_percent }) }}</p></div>
          <div class="mt-3 flex items-center gap-4">
            <input v-model.number="toPercent" type="range" min="30" max="95" step="5" class="h-2 flex-1 accent-[var(--app-primary)]" :aria-label="$t('governance.new.newMark')" />
            <span class="w-16 rounded-lg bg-primary/10 py-1.5 text-center text-lg font-bold tabular-nums text-primary-text">{{ toPercent }}%</span>
          </div>
          <p class="mt-2 text-xs text-muted-foreground">{{ $t(`governance.new.direction.${direction}`) }} {{ recent.total ? $t('governance.new.attempts', { total: recent.total, now: recent.now, from: bank.pass_percent, then: recent.then, to: toPercent }) : $t('governance.new.noAttempts') }}</p>
        </div>
        <label class="block text-sm font-medium">{{ $t('governance.new.why') }}<textarea v-model="why" rows="3" maxlength="2000" :placeholder="$t('governance.new.whyPlaceholder')" class="input mt-1.5 w-full text-sm" /></label>
      </div>

      <div v-else class="space-y-4">
        <div class="rounded-xl bg-card p-4 shadow-sm sm:p-6">
          <div class="flex items-center gap-2"><KindIcon :kind="kind ?? 'taxonomy'" size="sm" /><span class="text-xs font-medium text-muted-foreground">{{ $t(`governance.kind.${kind ?? 'taxonomy'}Proposal`) }}</span></div>
          <h2 class="mt-3 text-lg font-bold leading-snug">{{ proposalTitle(t, preview) }}</h2>
          <p class="mt-2 whitespace-pre-wrap break-words text-sm leading-relaxed text-muted-foreground">{{ why }}</p>
          <div class="mt-4"><ChangePreview :kind="kind ?? 'taxonomy'" :change="change" /></div>
        </div>
        <div class="rounded-xl bg-card p-4 shadow-sm sm:p-6">
          <p class="text-sm font-semibold">{{ $t('governance.new.next') }}</p>
          <ul class="mt-3 space-y-2.5 text-sm">
            <li class="flex gap-3"><span class="w-28 shrink-0 text-muted-foreground">{{ $t('governance.new.untilDate', { date: dates.opens }) }}</span>{{ $t('governance.new.nextDiscuss') }}</li>
            <li class="flex gap-3"><span class="w-28 shrink-0 text-muted-foreground">{{ dates.opens }} – {{ dates.closes }}</span>{{ $t('governance.new.nextVote', { needed: view.needed, seats: view.seats }) }}</li>
            <li class="flex gap-3"><span class="w-28 shrink-0 text-muted-foreground">{{ dates.closes }}</span>{{ $t('governance.new.nextResult') }}</li>
          </ul>
        </div>
      </div>

      <div class="mt-5 flex items-center justify-between gap-3">
        <AppButton variant="ghost" @click="step > 1 ? (step -= 1) : router.push('/community')">{{ $t(step > 1 ? 'common.actions.back' : 'common.actions.cancel') }}</AppButton>
        <AppButton :disabled="!kind || (step === 2 && !detailsReady) || busy" :loading="busy && step === 3" @click="next">{{ $t(step === 3 ? 'governance.new.publish' : step === 2 ? 'governance.new.review' : 'common.actions.next') }}</AppButton>
      </div>
    </template>
    <EmptyState v-else-if="view" class="mt-6" illustration="vote" compact :title="$t('governance.new.membersOnly')" :description="$t('governance.new.membersOnlyBody')">
      <template #action><AppButton variant="outline" @click="router.push('/community/council')">{{ $t('governance.list.seeCouncil') }}</AppButton></template>
    </EmptyState>
  </div>
</template>
