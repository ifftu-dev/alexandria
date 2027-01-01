<script setup lang="ts">
import { computed, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { spanLength } from '@/utils/shortAge'
import ChoiceCards from './ChoiceCards.vue'
import SignedNote from './SignedNote.vue'
import { personById, personName, reportUpheld } from './useCouncils'
import type { CouncilFinding, CouncilReport, CouncilReportAction, CouncilReportCan, CouncilView } from '@/types'

const props = defineProps<{ council: CouncilView; report: CouncilReport; now: number; busy: boolean }>()
const emit = defineEmits<{ act: [action: CouncilReportAction] }>()
const router = useRouter()
const { t, locale } = useI18n()

const can = (what: CouncilReportCan) => props.report.can.includes(what)
const name = (id: string) => personName(t, personById(props.council, id))
const isYou = (id: string) => !!personById(props.council, id)?.is_you
const you = computed(() => personName(t, props.council.people.find(p => p.is_you)))
const author = computed(() => name(props.report.course.author_id))
const reporter = computed(() => name(props.report.source.author_id))
const isAuthor = computed(() => isYou(props.report.course.author_id))
const until = (at: number | null) => spanLength(t, (at ?? props.now) - props.now)
const left = computed(() => until(props.report.deadline))
const late = computed(() => props.now >= (props.report.deadline ?? Infinity))
const day = (at: number) => new Date(at * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' })

/** Which of the panel's faces this reader sees. */
const face = computed(() => {
  const r = props.report
  switch (r.stage) {
    case 'reply': return isAuthor.value ? (can('reply') ? 'reply' : 'replied') : 'answer'
    case 'review': return can('review') ? 'review' : r.own_review ? 'sealed' : 'reviewing'
    case 'opening': return r.own_review ? 'sealed' : 'opening'
    case 'appeal': return can('decide') ? 'decide' : 'appealed'
    case 'ruled': return can('check') ? 'check' : 'ruling'
    default: return r.stage
  }
})
const answer = computed(() => {
  if (props.report.fixed_at) return ['fixed', t('governance.case.answer.changed')] as const
  if (props.report.reply) return ['replied', t('governance.case.answer.unchanged')] as const
  return can('ask') ? ['late', t('governance.case.answer.lateBody')] as const : ['waiting', t('governance.case.answer.waitingBody', { left: left.value })] as const
})

const text = ref('')
const appealing = ref(false)
const finding = ref<CouncilFinding | null>(null)
const decision = ref<'keep' | 'overturn' | null>(null)
const check = ref<'accept' | 'refuse' | null>(null)
const findings = computed(() => (['copied', 'credit', 'not_copied'] as const).map(value => ({ value, title: t(`governance.finding.${value}`), hint: t(`governance.finding.${value}Hint`) })))
const ruled = computed(() => (props.report.ruling ? t(`governance.finding.${props.report.ruling.finding}`) : ''))
const decisions = computed(() => [
  { value: 'keep' as const, title: t('governance.case.appeal.keep'), hint: t('governance.case.appeal.keepHint', { finding: ruled.value }) },
  { value: 'overturn' as const, title: t('governance.case.appeal.overturn'), hint: t(props.report.ruling?.finding === 'copied' ? 'governance.case.backInSearch' : 'governance.finding.not_copiedHint') },
])
const checks = computed(() => [
  { value: 'accept' as const, title: t('governance.case.check.accept'), hint: t('governance.case.backInSearch') },
  { value: 'refuse' as const, title: t('governance.case.check.refuse'), hint: t('governance.case.check.refuseHint') },
])
const otherJudge = computed(() => name(props.report.appeal?.panel.find(p => !isYou(p.person_id))?.person_id ?? ''))
const decided = computed(() => props.report.appeal?.panel.some(p => p.signed && isYou(p.person_id)))
/** What happened after the ruling, newest first. */
const after = computed(() => {
  const r = props.report
  const notes: string[] = []
  if (r.appeal?.overturned === false) notes.push(t(r.appeal.panel.length < 2 ? 'governance.case.ruling.unheard' : 'governance.case.ruling.kept'))
  if (reportUpheld(r) && r.ruling?.finding === 'copied') {
    if (r.fix_accepted) notes.unshift(t('governance.case.ruling.cleared'))
    else if (r.fixed_at) notes.unshift(t(r.fix_accepted === false ? 'governance.case.ruling.refused' : 'governance.case.ruling.checking'))
  }
  return notes
})
/** Three signed, but too few came back to open theirs. */
const unopened = computed(() => props.report.reviews.filter(r => r.signed).length >= 3)
const editCourse = () => router.push(`/instructor/composer/${props.report.course.id}`)
const fixing = computed(() => isAuthor.value && reportUpheld(props.report) && props.report.ruling?.finding === 'copied' && !props.report.fix_accepted)
</script>
<template>
  <section class="rounded-xl bg-card p-4 shadow-sm sm:p-5">
    <template v-if="face === 'reply' || face === 'replied'">
      <template v-if="face === 'reply'">
        <h2 class="text-sm font-semibold">{{ $t('governance.case.reply.title') }}</h2>
        <p class="mt-1 text-xs text-muted-foreground">{{ late ? $t('governance.case.reply.late', { name: reporter }) : $t('governance.case.reply.left', { left }) }}</p>
        <textarea v-model="text" rows="5" maxlength="2000" class="input mt-3 w-full resize-y" style="font-size:.875rem;padding:.5rem .75rem" :aria-label="$t('governance.case.reply.title')" />
        <AppButton class="mt-2 w-full" :disabled="busy || !text.trim()" @click="emit('act', { type: 'reply', text })">{{ $t('governance.case.reply.send') }}</AppButton>
      </template>
      <template v-else>
        <h2 class="text-sm font-semibold">{{ $t('governance.case.reply.sent') }}</h2>
        <p class="mt-1 text-xs text-muted-foreground">{{ $t('governance.case.reply.sentBody', { name: reporter }) }}</p>
      </template>
      <AppButton v-if="can('fix')" class="mt-2 w-full" variant="outline" :disabled="busy" @click="emit('act', { type: 'fix' })">{{ $t('governance.case.reply.sendVersion') }}</AppButton>
      <AppButton v-else class="mt-2 w-full" variant="outline" @click="editCourse">{{ $t('governance.case.reply.edit') }}</AppButton>
      <p class="mt-3 text-xs text-muted-foreground">{{ $t(can('fix') ? 'governance.case.reply.versionHint' : 'governance.case.reply.editHint', { name: reporter }) }}</p>
      <p v-if="face === 'reply'" class="mt-2 text-xs text-muted-foreground">{{ $t('governance.case.reply.public') }}</p>
    </template>

    <template v-else-if="face === 'answer'">
      <h2 class="text-sm font-semibold">{{ $t(`governance.case.answer.${answer[0]}`, { name: author }) }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ answer[1] }}</p>
      <AppButton v-if="can('ask')" class="mt-3 w-full" :disabled="busy" @click="emit('act', { type: 'ask' })">{{ $t('governance.case.answer.council') }}</AppButton>
      <AppButton v-if="can('withdraw')" class="mt-2 w-full" variant="outline" :disabled="busy" @click="emit('act', { type: 'withdraw' })">{{ $t('governance.case.answer.close') }}</AppButton>
      <p v-if="can('ask')" class="mt-3 text-xs text-muted-foreground">{{ $t('governance.case.answer.who', { council: council.name }) }}</p>
    </template>

    <template v-else-if="face === 'review'">
      <h2 class="text-sm font-semibold">{{ $t('governance.case.review.title') }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ $t('governance.case.review.signedAs', { name: you, left }) }}</p>
      <ChoiceCards v-model="finding" :options="findings" :label="$t('governance.case.review.title')" />
      <textarea v-model="text" rows="3" maxlength="2000" class="input mt-3 w-full resize-y" style="font-size:.875rem;padding:.5rem .75rem" :placeholder="$t('governance.case.review.reason')" :aria-label="$t('governance.case.review.reason')" />
      <AppButton class="mt-2 w-full" :disabled="busy || !finding || !text.trim()" @click="finding && emit('act', { type: 'review', finding, reason: text })">{{ $t('governance.case.review.sign') }}</AppButton>
    </template>

    <template v-else-if="face === 'sealed' && report.own_review">
      <SignedNote :title="$t('governance.case.review.said', { finding: $t(`governance.finding.${report.own_review.finding}`) })" />
      <p class="mt-3 text-xs text-muted-foreground">{{ $t(report.stage === 'opening' ? 'governance.case.review.openingBody' : 'governance.case.review.sealed', { left }) }}</p>
    </template>

    <template v-else-if="face === 'reviewing' || face === 'opening'">
      <h2 class="text-sm font-semibold">{{ $t(`governance.case.review.${face}`) }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ $t(`governance.case.review.${face}Body`, { left }) }}</p>
    </template>

    <template v-else-if="face === 'decide' && report.appeal">
      <h2 class="text-sm font-semibold">{{ $t('governance.case.appeal.title', { name: author }) }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ $t('governance.case.appeal.signedAs', { name: you, other: otherJudge }) }}</p>
      <p class="mt-3 whitespace-pre-wrap break-words rounded-lg bg-muted/50 p-3 text-sm leading-6">{{ report.appeal.reason }}</p>
      <ChoiceCards v-model="decision" :options="decisions" :label="$t('governance.case.appeal.decision')" />
      <AppButton class="mt-3 w-full" :disabled="busy || !decision" @click="emit('act', { type: 'decide', overturn: decision === 'overturn' })">{{ $t('governance.case.appeal.sign') }}</AppButton>
    </template>

    <template v-else-if="face === 'appealed' && report.appeal">
      <SignedNote v-if="decided" class="mb-3" :title="$t('governance.case.appeal.decided')" />
      <h2 class="text-sm font-semibold">{{ $t('governance.case.appeal.title', { name: author }) }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ $t('governance.case.appeal.waiting', { left }) }}</p>
      <p class="mt-3 whitespace-pre-wrap break-words rounded-lg bg-muted/50 p-3 text-sm leading-6">{{ report.appeal.reason }}</p>
    </template>

    <template v-else-if="face === 'check'">
      <h2 class="text-sm font-semibold">{{ $t('governance.case.answer.fixed', { name: author }) }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ $t('governance.case.check.body', { name: you }) }}</p>
      <ChoiceCards v-model="check" :options="checks" :label="$t('governance.case.check.label')" />
      <AppButton class="mt-3 w-full" :disabled="busy || !check" @click="report.fix_id && emit('act', { type: 'check', fix_id: report.fix_id, ok: check === 'accept' })">{{ $t('governance.case.appeal.sign') }}</AppButton>
    </template>

    <template v-else-if="report.ruling">
      <p class="text-base font-bold">{{ report.appeal?.overturned ? $t('governance.case.ruling.overturned') : ruled }}</p>
      <p class="text-xs text-muted-foreground">{{ $t('governance.case.ruling.agreed', { count: report.ruling.agreed, finding: ruled, date: day(report.ruling.at) }) }}</p>
      <p v-for="note in after" :key="note" class="mt-3 text-sm">{{ note }}</p>
      <p v-if="!report.fix_accepted" class="mt-3 rounded-lg bg-muted/50 p-3 text-xs leading-relaxed text-muted-foreground">{{ $t(`governance.case.ruling.${report.appeal?.overturned ? 'not_copied' : report.ruling.finding}`) }}</p>
      <template v-if="fixing">
        <AppButton v-if="can('fix')" class="mt-3 w-full" :disabled="busy" @click="emit('act', { type: 'fix' })">{{ $t('governance.case.ruling.send') }}</AppButton>
        <AppButton v-else-if="report.fix_accepted !== null || !report.fixed_at" class="mt-3 w-full" @click="editCourse">{{ $t('governance.case.ruling.fix') }}</AppButton>
      </template>
      <template v-if="can('appeal')">
        <template v-if="appealing">
          <textarea v-model="text" rows="4" maxlength="2000" class="input mt-3 w-full resize-y" style="font-size:.875rem;padding:.5rem .75rem" :placeholder="$t('governance.case.ruling.appealReason')" :aria-label="$t('governance.case.ruling.appealReason')" />
          <AppButton class="mt-2 w-full" variant="outline" :disabled="busy || !text.trim()" @click="emit('act', { type: 'appeal', reason: text })">{{ $t('governance.case.ruling.appealSend') }}</AppButton>
        </template>
        <AppButton v-else class="mt-2 w-full" variant="outline" @click="appealing = true">{{ $t('governance.case.ruling.appeal') }}</AppButton>
        <p class="mt-3 text-xs text-muted-foreground">{{ $t('governance.case.ruling.appealNote', { left: until(report.appeal_until) }) }}</p>
      </template>
    </template>

    <template v-else>
      <h2 class="text-sm font-semibold">{{ $t(`governance.report.status.${report.stage}`) }}</h2>
      <p class="mt-1 text-xs text-muted-foreground">{{ report.stage === 'withdrawn' ? $t('governance.case.withdrawnBody', { name: reporter }) : $t(`governance.case.${report.split ? 'split' : unopened ? 'unopened' : 'tooFew'}`) }}</p>
    </template>

    <p v-if="can('step_aside')" class="mt-3 text-xs text-muted-foreground">{{ $t('governance.case.review.know') }} <button type="button" :disabled="busy" class="font-medium text-primary hover:underline disabled:opacity-50" @click="emit('act', { type: 'step_aside' })">{{ $t('governance.case.review.stepAside') }}</button></p>
    <button v-if="can('move_on')" type="button" :disabled="busy" class="mt-3 text-xs font-medium text-governance-dark underline-offset-2 hover:underline disabled:opacity-50" @click="emit('act', { type: 'move_on' })">{{ $t('governance.case.moveOn') }}</button>
  </section>
</template>
