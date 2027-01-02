<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton, EmptyState } from '@/components/ui'
import TestCouncilNote from './TestCouncilNote.vue'
import CouncilPicker from './CouncilPicker.vue'
import KindIcon from './KindIcon.vue'
import ChangePreview from './ChangePreview.vue'
import { changeTitle, members, useCouncils, type ProposalKind } from './useCouncils'
import type { CouncilAssessment, CouncilChange, CouncilProposalDraft, SkillInfo, SubjectInfo } from '@/types'
import { vFormulaText } from '@/utils/formulas'

const router = useRouter()
const { t, locale } = useI18n()
const { invoke } = useLocalApi()
const { view, councils, council, failure, busy, propose, assessments: loadAssessments } = useCouncils()

const step = ref(1)
const kind = ref<ProposalKind | null>(null)
const adds = ref<'skill' | 'subject'>('skill')
const name = ref('')
const why = ref('')
const subjects = ref<SubjectInfo[]>([])
const skills = ref<SkillInfo[]>([])
const subjectId = ref('')
const prerequisiteId = ref('')
const assessments = ref<CouncilAssessment[]>([])
const bankId = ref('')
const toPercent = ref(70)
const mine = computed(() => councils.value.filter(c => c.member))

watch(() => council.value?.id, async id => {
  if (!id || !council.value) return
  const [s, a] = await Promise.all([
    invoke<SubjectInfo[]>('list_subjects', { subjectFieldId: council.value.subject_field_id }).catch(() => []),
    loadAssessments(id).catch(() => []),
  ])
  if (council.value?.id !== id) return
  subjects.value = s
  assessments.value = a
  subjectId.value = s[0]?.id ?? ''
  bankId.value = a[0]?.bank_id ?? ''
  if (!a.length && kind.value === 'pass_mark') kind.value = null
}, { immediate: true })
watch(subjectId, async id => {
  skills.value = id ? await invoke<SkillInfo[]>('list_skills', { subjectId: id }).catch(() => []) : []
  prerequisiteId.value = ''
})
const bank = computed(() => assessments.value.find(a => a.bank_id === bankId.value))
watch(bank, b => { if (b) toPercent.value = Math.min(95, Math.max(30, Math.round((b.pass_percent + 10) / 5) * 5)) })

const subject = computed(() => subjects.value.find(s => s.id === subjectId.value))
const prerequisite = computed(() => skills.value.find(s => s.id === prerequisiteId.value))
const taken = computed(() => {
  const n = name.value.trim().toLowerCase()
  return !!n && (adds.value === 'skill' ? skills.value : subjects.value).some(s => s.name.toLowerCase() === n)
})
const detailsReady = computed(() => {
  if (!why.value.trim()) return false
  if (kind.value === 'pass_mark') return !!bank.value && toPercent.value !== bank.value.pass_percent
  return name.value.trim().length >= 2 && !taken.value && (adds.value === 'subject' || !!subject.value)
})

/** The change as the review step and preview show it. */
const change = computed<CouncilChange>(() => {
  if (kind.value === 'pass_mark') return { adds: 'pass_mark', bank_id: bankId.value, assessment: bank.value?.label ?? '', from_percent: bank.value?.pass_percent ?? 0, to_percent: toPercent.value }
  if (adds.value === 'subject') return { adds: 'subject', name: name.value.trim() }
  return { adds: 'skill', name: name.value.trim(), subject_id: subjectId.value, subject: subject.value?.name ?? '', prerequisite_id: prerequisite.value?.id, prerequisite: prerequisite.value?.name }
})

const recent = computed(() => {
  const scores = bank.value?.recent_scores ?? []
  const at = (percent: number) => scores.filter(s => s * 100 >= percent).length
  return { total: scores.length, now: at(bank.value?.pass_percent ?? 0), then: at(toPercent.value) }
})
const direction = computed(() => (toPercent.value > (bank.value?.pass_percent ?? 0) ? 'harder' : toPercent.value < (bank.value?.pass_percent ?? 0) ? 'easier' : 'same'))

const dates = computed(() => {
  const now = Date.now()
  // A discussion of minutes needs the time, not only the day.
  const clock = council.value?.short ? { hour: 'numeric', minute: '2-digit' } as const : {}
  const fmt = (ms: number) => new Date(ms).toLocaleString(locale.value, { month: 'short', day: 'numeric', ...clock })
  const opens = now + (council.value?.discussion_secs ?? 0) * 1000
  return { opens: fmt(opens), closes: fmt(opens + (council.value?.voting_secs ?? 0) * 1000) }
})

async function publish() {
  if (!kind.value || !council.value) return
  const draft: CouncilProposalDraft = kind.value === 'pass_mark'
    ? { adds: 'pass_mark', bank_id: bankId.value, to_percent: toPercent.value }
    : adds.value === 'subject'
      ? { adds: 'subject', name: name.value.trim() }
      : { adds: 'skill', name: name.value.trim(), subject_id: subjectId.value, prerequisite_id: prerequisiteId.value || null }
  try {
    const id = await propose(council.value.id, draft, why.value.trim())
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
    <router-link :to="{ path: '/community', query: { council: council?.id } }" class="page-back mb-3 inline-flex items-center gap-2 text-xs text-muted-foreground hover:text-foreground"><span class="rtl:-scale-x-100" aria-hidden="true">←</span> {{ $t('nav.primary.community') }}</router-link>
    <h1 class="page-title">{{ $t('governance.new.title') }}</h1>
    <template v-if="council?.member">
      <ol class="mt-3 flex items-center gap-2 text-xs" :aria-label="$t('governance.new.steps')">
        <template v-for="(s, i) in stepKeys" :key="s">
          <li class="flex items-center gap-1.5 font-medium" :aria-current="step === i + 1 ? 'step' : undefined" :class="step === i + 1 ? 'text-primary' : step > i + 1 ? 'text-foreground' : 'text-muted-foreground'"><span class="flex h-5 w-5 items-center justify-center rounded-full text-[10px] font-bold" :class="step === i + 1 ? 'bg-primary text-primary-foreground' : step > i + 1 ? 'bg-success/15 text-green-700 dark:text-green-400' : 'bg-muted'">{{ step > i + 1 ? '✓' : i + 1 }}</span>{{ $t(`governance.new.step.${s}`) }}</li>
          <li v-if="i < 2" class="h-px min-w-4 flex-1 bg-border" aria-hidden="true" />
        </template>
      </ol>
      <TestCouncilNote class="my-4" />
      <p v-if="failure" role="alert" class="mb-4 rounded-xl bg-error/10 p-3 text-sm text-error">{{ $t(failure) }}</p>

      <div v-if="step === 1">
        <template v-if="mine.length > 1">
          <p class="mb-2 text-sm font-semibold">{{ $t('governance.list.councils') }}</p>
          <CouncilPicker class="mb-5" :councils="mine" :selected="council.id" @select="id => router.replace({ query: { council: id } })" />
        </template>
        <p class="mb-3 text-sm font-semibold">{{ $t('governance.new.whatChanges') }}</p>
        <div class="grid gap-3 sm:grid-cols-2" role="radiogroup" :aria-label="$t('governance.new.whatChanges')">
          <button v-for="k in kinds" :key="k" type="button" role="radio" :aria-checked="kind === k" :disabled="k === 'pass_mark' && !assessments.length" class="flex flex-col disabled:opacity-50 rounded-xl border-2 bg-card p-4 text-start shadow-sm transition-colors sm:p-5" :class="kind === k ? 'border-primary' : 'border-transparent hover:border-border'" @click="kind = k">
            <span class="flex w-full items-start gap-3"><KindIcon :kind="k" /><span class="min-w-0 flex-1"><span class="block text-base font-semibold">{{ $t(`governance.new.kind.${k}`) }}</span><span class="mt-0.5 block text-sm text-muted-foreground">{{ $t(k === 'pass_mark' && !assessments.length ? 'governance.new.noAssessments' : `governance.new.kind.${k}Body`) }}</span></span>
              <span class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full border-2" :class="kind === k ? 'border-primary bg-primary' : 'border-border'" aria-hidden="true"><span v-if="kind === k" class="h-2 w-2 rounded-full bg-primary-foreground" /></span></span>
            <span class="mt-4 hidden w-full items-center justify-center gap-2 rounded-lg bg-muted/50 px-3 py-5 text-sm sm:flex" aria-hidden="true">
              <template v-if="k === 'taxonomy'"><span class="rounded-md border border-border bg-card px-2 py-1 text-xs">{{ $t('governance.new.kind.sampleSkill') }}</span><span class="text-muted-foreground rtl:-scale-x-100">→</span><span class="rounded-md border-2 border-dashed border-green-600/50 bg-green-600/10 px-2 py-1 text-xs font-semibold text-green-700 dark:text-green-400">+ {{ $t('governance.new.kind.newSkill') }}</span></template>
              <template v-else><span class="text-xl font-bold tabular-nums text-muted-foreground line-through">60%</span><span class="text-muted-foreground rtl:-scale-x-100">→</span><span class="text-xl font-bold tabular-nums text-primary">70%</span></template>
            </span>
          </button>
        </div>
        <p class="mt-3 text-xs text-muted-foreground">{{ $t('governance.new.onlyTwo', { needed: council.needed, seats: members(council).length }) }}</p>
      </div>

      <div v-else-if="step === 2 && kind === 'taxonomy'" class="space-y-5 rounded-xl bg-card p-4 shadow-sm sm:p-6">
        <div>
          <p class="mb-2 text-sm font-medium">{{ $t('governance.new.addA') }}</p>
          <div class="inline-flex rounded-full bg-muted/60 p-1 text-sm font-medium" role="radiogroup" :aria-label="$t('governance.new.addA')"><button v-for="w in ['skill', 'subject'] as const" :key="w" type="button" role="radio" :aria-checked="adds === w" class="rounded-full px-4 py-1.5" :class="adds === w ? 'bg-card shadow-sm' : 'text-muted-foreground'" @click="adds = w">{{ $t(`governance.new.adds.${w}`) }}</button></div>
        </div>
        <label class="block text-sm font-medium">{{ $t('governance.new.name') }}<input v-model="name" maxlength="80" class="input mt-1.5 w-full" /></label>
        <p v-if="taken" class="-mt-3 text-xs text-error">{{ $t('governance.errors.nameTaken') }}</p>
        <label v-if="adds === 'skill'" class="block text-sm font-medium">{{ $t('governance.new.subject') }}<select v-model="subjectId" class="input mt-1.5 w-full"><option v-for="s in subjects" :key="s.id" :value="s.id">{{ s.name }}</option></select></label>
        <label v-if="adds === 'skill'" class="block text-sm font-medium">{{ $t('governance.new.after') }}<select v-model="prerequisiteId" class="input mt-1.5 w-full"><option value="">{{ $t('governance.new.noPrerequisite') }}</option><option v-for="s in skills" :key="s.id" :value="s.id">{{ s.name }}</option></select></label>
        <label class="block text-sm font-medium">{{ $t('governance.new.why') }}<textarea v-model="why" rows="3" maxlength="2000" :placeholder="$t('governance.new.whyPlaceholder')" class="input mt-1.5 w-full text-sm" /></label>
        <div v-if="name.trim()" class="rounded-lg bg-muted/40 p-3">
          <p class="mb-2 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">{{ $t('governance.new.preview') }}</p>
          <ChangePreview :change="change" :field="council.name" :field-icon="council.field_icon" />
        </div>
      </div>

      <div v-else-if="step === 2" class="space-y-5 rounded-xl bg-card p-4 shadow-sm sm:p-6">
        <label class="block text-sm font-medium">{{ $t('governance.new.assessment') }}<select v-model="bankId" class="input mt-1.5 w-full"><option v-for="a in assessments" :key="a.bank_id" :value="a.bank_id">{{ a.label }}</option></select></label>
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
          <h2 class="mt-3 text-lg font-bold leading-snug">{{ changeTitle(t, change, council) }}</h2>
          <p class="mt-2 whitespace-pre-wrap break-words text-sm leading-relaxed text-muted-foreground" v-formula-text="why" />
          <div class="mt-4"><ChangePreview :change="change" :field="council.name" :field-icon="council.field_icon" /></div>
        </div>
        <div class="rounded-xl bg-card p-4 shadow-sm sm:p-6">
          <p class="text-sm font-semibold">{{ $t('governance.new.next') }}</p>
          <ul class="mt-3 space-y-2.5 text-sm">
            <li class="flex gap-3"><span class="w-28 shrink-0 text-muted-foreground">{{ $t('governance.new.untilDate', { date: dates.opens }) }}</span>{{ $t('governance.new.nextDiscuss') }}</li>
            <li class="flex gap-3"><span class="w-28 shrink-0 text-muted-foreground">{{ dates.opens }} – {{ dates.closes }}</span>{{ $t('governance.new.nextVote', { needed: council.needed, seats: members(council).length }) }}</li>
            <li class="flex gap-3"><span class="w-28 shrink-0 text-muted-foreground">{{ dates.closes }}</span>{{ $t('governance.new.nextResult') }}</li>
          </ul>
        </div>
      </div>

      <div class="mt-5 flex items-center justify-between gap-3">
        <AppButton variant="ghost" @click="step > 1 ? (step -= 1) : router.push({ path: '/community', query: { council: council?.id } })">{{ $t(step > 1 ? 'common.actions.back' : 'common.actions.cancel') }}</AppButton>
        <AppButton :disabled="!kind || (step === 2 && !detailsReady) || busy" :loading="busy && step === 3" @click="next">{{ $t(step === 3 ? 'governance.new.publish' : step === 2 ? 'governance.new.review' : 'common.actions.next') }}</AppButton>
      </div>
    </template>
    <EmptyState v-else-if="view" class="mt-6" illustration="vote" compact :title="$t('governance.new.membersOnly')" :description="$t('governance.new.membersOnlyBody')">
      <template #action><AppButton variant="outline" @click="router.push({ path: '/community/council', query: { council: council?.id } })">{{ $t('governance.list.seeCouncil') }}</AppButton></template>
    </EmptyState>
  </div>
</template>
