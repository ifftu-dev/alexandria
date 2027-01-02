<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import ReviewAttachments from './ReviewAttachments.vue'
import { AppButton, AppTextarea, ConfirmDialog } from '@/components/ui'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useLocalApi } from '@/composables/useLocalApi'
import { useLearnerName } from '@/composables/useLearnerName'
import { useStaffNames } from '@/composables/useStaffNames'
import type { CourseStaffList, IrlDecisionKind, IrlReviewDraft, IrlStaffReview } from '@/types'
import { vFormulaText } from '@/utils/formulas'

const props = defineProps<{ courseId: string; attemptId: string; claim?: boolean }>()
const { t } = useI18n()
const session = getProfileSessionToken()
const { invoke } = useLocalApi()
const router = useRouter()
type Delivery = NonNullable<IrlStaffReview['delivery']>
const review = ref<IrlStaffReview>()
const recorded = ref<Delivery>()
const delivery = computed(() => recorded.value ?? review.value?.delivery)
const draft = ref<IrlReviewDraft>()
const confirmDiscard = ref<((discard: boolean) => void) | null>(null)
function answerDiscard(discard: boolean) {
  confirmDiscard.value?.(discard)
  confirmDiscard.value = null
}
const error = ref('')
const busy = ref(false)
const nextOwner = ref('')
const staffNames = useStaffNames()
const learnerName = useLearnerName()
// Everyone on the course's teaching team, for the reassign menu.
const team = ref<string[]>([])
const reassignTargets = computed(() => team.value.filter(did => did !== review.value?.reviewer_did))
watch(review, current => {
  if (!current) return
  void learnerName.ensure(current.learner_did)
  void staffNames.ensure([current.reviewer_did, ...current.decisions.map(item => item.reviewer_did), ...current.notes.map(note => note.author_did), ...team.value])
})
const reason = draftField('reason')
const resolutionReason = ref('')
const clock = ref<'submitted_at' | 'received_at'>('submitted_at')
const due = draftField('due')
function draftField(key: 'reason' | 'due') {
  return computed({
    get: () => typeof draft.value?.viewport[key] === 'string' ? String(draft.value.viewport[key]) : '',
    set: (value: string) => { if (draft.value) draft.value.viewport = { ...draft.value.viewport, [key]: value } },
  })
}
const manualPercent = computed({
  get: () => draft.value?.manual_score == null ? '' : Math.round(draft.value.manual_score * 100),
  set: (percent: string | number) => { if (draft.value) draft.value.manual_score = percent === '' ? null : Number(percent) / 100 },
})
const cutoffPassed = computed(() => Date.now() >= Date.parse(review.value?.attempt.config.cutoff_at ?? ''))
const validDue = computed(() => due.value ? Date.parse(due.value) > Date.now() : !cutoffPassed.value)
const revision = computed(() => review.value?.attempt.revisions.find(r => r.number === draft.value?.revision))
const rubric = computed(() => review.value?.attempt.config.rubric ?? [])
const stale = computed(() => draft.value?.base_version !== review.value?.decision_version)
const closed = computed(() => ['released', 'revision_requested'].includes(review.value?.attempt.review_state ?? ''))
const score = computed(() => {
  if (!rubric.value.length) return draft.value?.manual_score ?? undefined
  let weighted = 0
  let weights = 0
  for (const criterion of rubric.value) {
    const level = criterion.levels.find(l => l.id === draft.value?.marks[criterion.id])
    if (!level) return undefined
    weighted += level.score * criterion.weight
    weights += criterion.weight
  }
  return weighted / weights
})

const selected = computed(() => rubric.value.find(c => c.id === draft.value?.criterion) ?? rubric.value[0])
const myReview = computed(() => !!review.value && review.value.actor_did === review.value.reviewer_did)
const canMark = computed(() => !recorded.value && delivery.value !== 'queued' && myReview.value && !closed.value && !review.value?.conflicted && !stale.value)
const levelDescription = computed(() => selected.value?.levels.find(level => level.id === draft.value?.marks[selected.value!.id])?.description)
const pane = computed(() => draft.value?.viewport.pane === 'rubric' ? 'rubric' : 'evidence')
function showPane(value: string) {
  if (draft.value) draft.value.viewport = { ...draft.value.viewport, pane: value }
}

function checkSession() {
  if (getProfileSessionToken() !== session) throw new Error(t('instructor.workspace.profileChanged'))
}

function staff(action: object) {
  checkSession()
  return invoke<IrlStaffReview>('irl_staff_review', { courseId: props.courseId, attemptId: props.attemptId, action })
}

async function perform(fn: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try { await fn() }
  catch (cause) { error.value = String(cause) }
  finally { busy.value = false }
}

let saved = ''
const saving = ref(false)
const saveFailed = ref(false)
let writes = Promise.resolve()
function open(view: IrlStaffReview) {
  review.value = view
  const previous = [...view.decisions].sort((a, b) => (b.applied_version ?? 0) - (a.applied_version ?? 0))[0]?.request
  const recommendation = previous?.decision.kind === 'recommend' ? previous.draft : undefined
  const initial = view.draft ?? {
    revision: recommendation?.revision ?? view.attempt.revisions[view.attempt.revisions.length - 1]!.number, base_version: view.decision_version,
    manual_score: previous?.decision.kind === 'recommend' ? previous.decision.score : null,
    criterion: view.attempt.config.rubric[0]?.id ?? null, viewport: {}, marks: { ...recommendation?.marks }, feedback: recommendation?.feedback ?? '', private_note: '',
  }
  if (!initial.viewport || typeof initial.viewport !== 'object' || Array.isArray(initial.viewport)) initial.viewport = {}
  saved = JSON.stringify(initial)
  draft.value = initial
}

function persist(serialized: string | undefined) {
  if (!serialized || serialized === saved || !review.value || review.value.conflicted || closed.value || stale.value) return
  saved = serialized
  saving.value = true
  saveFailed.value = false
  writes = writes.then(async () => {
    if (serialized !== saved) return
    try {
      await staff({ kind: 'save_draft', draft: JSON.parse(serialized) as IrlReviewDraft })
    } catch (cause) {
      if (serialized === saved) {
        saved = ''
        saveFailed.value = true
        error.value = String(cause)
      }
    } finally {
      if (serialized === saved || saveFailed.value) saving.value = false
    }
  })
}
watch(() => JSON.stringify(draft.value), persist, { flush: 'sync' })

onBeforeRouteLeave(async () => {
  await writes
  if (saveFailed.value) {
    persist(JSON.stringify(draft.value))
    await writes
  }
  if (!saveFailed.value) return true
  if (confirmDiscard.value) return false
  return new Promise<boolean>(resolve => { confirmDiscard.value = resolve })
})
onMounted(() => perform(async () => open(await staff({ kind: props.claim ? 'claim' : 'open' }))))
onMounted(async () => {
  const list = await invoke<CourseStaffList | null>('course_staff_get_list', { courseId: props.courseId }).catch(() => null)
  const owner = list?.payload.owner_did
  team.value = [...new Set([...(owner ? [owner] : []), ...(list?.payload.entries ?? []).map(entry => entry.staff_did)])]
  void staffNames.ensure(team.value)
})

async function update(action: object) {
  await perform(async () => {
    await writes
    open(await staff(action))
  })
}

async function decide(decision: IrlDecisionKind) {
  await perform(async () => {
    await writes
    if (stale.value || saveFailed.value) throw new Error(t('instructor.workspace.refreshDraft'))
    checkSession()
    const request = { operation_id: crypto.randomUUID(), draft: draft.value, decision }
    const receipt = await invoke<{ conflicted: boolean; delivery?: Delivery }>('irl_review_decide', { courseId: props.courseId, attemptId: props.attemptId, request })
    if (receipt.conflicted) {
      recorded.value = 'conflict'
      const latest = await staff({ kind: 'open' })
      open(latest)
      if (latest.conflicted) recorded.value = undefined
    } else if (receipt.delivery) recorded.value = receipt.delivery
    else await backToQueue()
  })
}

function backToQueue() {
  return router.push({ path: '/instructor/inbox', query: { course: props.courseId } })
}
async function addNote() {
  if (!draft.value) return
  const text = draft.value.private_note
  await perform(async () => {
    await writes
    open(await staff({ kind: 'note', text }))
    if (draft.value) draft.value.private_note = ''
  })
}
</script>

<template>
  <div class="space-y-4 text-foreground">
    <ConfirmDialog :open="!!confirmDiscard" :title="t('instructor.studio.unsaved')" :message="t('instructor.studio.discardMessage')" :confirm-label="t('instructor.studio.discard')" @confirm="answerDiscard(true)" @cancel="answerDiscard(false)" />
    <h1 class="text-2xl font-bold">{{ $t('instructor.submissionReview.title') }}</h1>
    <p v-if="error" role="alert" class="break-words text-error">{{ error }}
      <AppButton v-if="saveFailed" size="sm" @click="persist(JSON.stringify(draft))">{{ $t('instructor.workspace.retrySave') }}</AppButton>
    </p>
    <aside v-if="delivery" class="space-y-2 rounded-lg border border-border bg-card p-4">
      <p role="status">{{ $t('instructor.workspace.delivery.' + delivery) }}</p>
      <AppButton v-if="recorded" variant="outline" @click="backToQueue">{{ $t('nav.primary.inbox') }}</AppButton>
    </aside>
    <template v-if="review && draft && !recorded">
      <header class="space-y-1">
        <p class="text-sm text-muted-foreground">{{ $t('instructor.workspace.pluginLearner', { version: review.attempt.plugin_version, learner: learnerName.of(review.learner_did) }) }}</p>
        <p class="break-all text-sm">{{ $t('instructor.workspace.reviewer', { reviewer: staffNames.nameOf(review.reviewer_did) }) }}</p>
      </header>
      <div class="flex gap-2 md:hidden">
        <AppButton v-for="tab in ['evidence', 'rubric']" :key="tab" :variant="pane === tab ? 'primary' : 'outline'" :aria-pressed="pane === tab" @click="showPane(tab)">{{ $t('instructor.workspace.' + tab) }}</AppButton>
      </div>
      <div class="grid items-start gap-4 md:grid-cols-2">
        <section class="review-card" :class="{ 'hidden md:grid': pane !== 'evidence' }">
          <h2>{{ $t('instructor.workspace.evidence') }}</h2>
          <p class="whitespace-pre-wrap" v-formula-text="review.attempt.config.prompt" />
          <label>{{ $t('instructor.workspace.evidenceRevision') }}
            <select v-model="draft.revision" :disabled="busy">
              <option v-for="rev in review.attempt.revisions" :key="rev.number" :value="rev.number">{{ rev.number }}</option>
            </select>
          </label>
          <template v-if="revision">
            <p class="text-xs text-muted-foreground">{{ $t('instructor.workspace.submitted', { time: revision.submitted_at }) }}<br>{{ $t('instructor.workspace.received', { time: revision.received_at }) }}</p>
            <p class="whitespace-pre-wrap" v-formula-text="revision.comment" />
            <ReviewAttachments :key="revision.number" v-model="draft.viewport" :course-id="courseId" :attempt-id="attemptId" :evidence="revision" />
          </template>
        </section>
        <section class="review-card" :class="{ 'hidden md:grid': pane !== 'rubric' }">
          <h2>{{ $t('instructor.workspace.rubric') }}</h2>
          <p v-if="review.conflicted" role="status">{{ $t('instructor.workspace.conflictHint') }}</p>
          <AppButton v-if="stale && !review.conflicted && !closed" variant="outline" @click="draft.base_version = review.decision_version">{{ $t('instructor.workspace.useDraft') }}</AppButton>
          <fieldset v-if="canMark" class="grid min-w-0 gap-3" :disabled="busy">
            <template v-if="selected">
              <label>{{ $t('instructor.workspace.criterion') }}
                <select v-model="draft.criterion"><option v-for="c in rubric" :key="c.id" :value="c.id">{{ c.title }}</option></select>
              </label>
              <p>{{ selected.description }}</p>
              <label>{{ $t('instructor.workspace.mark') }}
                <select :value="draft.marks[selected.id] ?? ''" @change="draft.marks[selected.id] = ($event.target as HTMLSelectElement).value">
                  <option disabled value="">{{ $t('instructor.workspace.unmarked') }}</option>
                  <option v-for="level in selected.levels" :key="level.id" :value="level.id">{{ level.label }}</option>
                </select>
              </label>
              <p v-if="levelDescription">{{ levelDescription }}</p>
            </template>
            <label v-else>{{ $t('instructor.workspace.score') }} <input v-model.number="manualPercent" type="number" min="0" max="100"></label>
            <p v-if="score != null && rubric.length">{{ $t('instructor.workspace.overall', { percent: Math.round(score * 100) }) }}</p>
            <AppTextarea v-model="draft.feedback" :label="$t('instructor.workspace.feedback')" />
            <p role="status" class="text-xs text-muted-foreground">{{ $t(saving ? 'instructor.workspace.saving' : saveFailed ? 'instructor.workspace.unsaved' : 'instructor.workspace.saved') }}</p>
            <label>{{ $t('instructor.workspace.due') }} <input v-model="due" type="datetime-local" :required="cutoffPassed"></label>
            <small v-if="cutoffPassed">{{ $t('instructor.workspace.pastCutoff') }}</small>
            <small>{{ $t('instructor.workspace.revisionAudience') }}</small>
            <AppButton variant="outline" :disabled="!draft.feedback.trim() || !validDue" @click="decide({ kind: 'revision', new_due_at: due ? new Date(due).toISOString() : null })">{{ $t('instructor.workspace.revise') }}</AppButton>
            <small>{{ $t('instructor.workspace.gradeAudience') }}</small>
            <AppButton variant="outline" :disabled="score == null || score < 0 || score > 1" @click="score != null && decide({ kind: 'recommend', score })">{{ $t('instructor.workspace.recommend') }}</AppButton>
            <AppButton v-if="review.capabilities.can_release_grades" :disabled="score == null || score < 0 || score > 1" @click="score != null && decide({ kind: 'release', score })">{{ $t('instructor.workspace.release') }}</AppButton>
          </fieldset>
          <fieldset v-if="!closed && !review.conflicted" :disabled="busy" class="grid min-w-0 gap-2 border-t border-border pt-3">
            <h3 class="font-semibold">{{ $t('instructor.workspace.staffOnly') }}</h3>
            <AppTextarea v-model="draft.private_note" :label="$t('instructor.workspace.privateNote')" />
            <AppButton variant="outline" :disabled="!draft.private_note.trim()" @click="addNote">{{ $t('instructor.workspace.addNote') }}</AppButton>
            <label>{{ $t('instructor.workspace.reason') }}<input v-model="reason"></label>
            <AppButton v-if="canMark" variant="outline" :disabled="!reason.trim()" @click="decide({ kind: 'escalate', reason })">{{ $t('instructor.workspace.escalate') }}</AppButton>
            <label>{{ $t('instructor.workspace.disputed') }}<select v-model="clock"><option value="submitted_at">{{ $t('instructor.workspace.submitClock') }}</option><option value="received_at">{{ $t('instructor.workspace.receiptClock') }}</option></select></label>
            <AppButton variant="outline" :disabled="!reason.trim()" @click="update({ kind: 'flag_timestamp', revision: draft.revision, clock, reason })">{{ $t('instructor.workspace.flagTime') }}</AppButton>
            <template v-if="review.capabilities.can_manage_staff">
              <AppButton v-if="!myReview" variant="outline" @click="update({ kind: 'assign', reviewer_did: review.actor_did })">{{ $t('instructor.workspace.takeOver') }}</AppButton>
              <template v-if="reassignTargets.length">
                <label>{{ $t('instructor.workspace.assignTo') }}
                  <select v-model="nextOwner">
                    <option disabled value="">{{ $t('instructor.workspace.chooseStaff') }}</option>
                    <option v-for="did in reassignTargets" :key="did" :value="did">{{ staffNames.nameOf(did) }}</option>
                  </select>
                </label>
                <AppButton variant="outline" :disabled="!nextOwner" @click="update({ kind: 'assign', reviewer_did: nextOwner })">{{ $t('instructor.workspace.reassign') }}</AppButton>
              </template>
            </template>
          </fieldset>
        </section>
      </div>
      <section v-if="review.decisions.length || review.notes.length" class="review-card">
        <h2>{{ $t('instructor.workspace.history') }}</h2>
        <label v-if="review.conflicted && review.capabilities.can_manage_staff">{{ $t('instructor.workspace.resolutionReason') }}<input v-model="resolutionReason"></label>
        <article v-for="item in review.decisions" :key="item.request.operation_id" class="grid gap-1 border-t border-border pt-2">
          <strong>{{ $t('instructor.workspace.decisions.' + item.request.decision.kind) }} · {{ staffNames.nameOf(item.reviewer_did) }}</strong>
          <small>{{ $t('instructor.workspace.evidenceRevision') }} {{ item.request.draft.revision }}</small>
          <p v-formula-text="item.request.draft.feedback" />
          <dl><div v-for="(level, id) in item.request.draft.marks" :key="id">
            <dt>{{ rubric.find(c => c.id === id)?.title ?? id }}</dt>
            <dd>{{ rubric.find(c => c.id === id)?.levels.find(l => l.id === level)?.label ?? level }}</dd>
          </div></dl>
          <p v-if="'score' in item.request.decision">{{ $t('instructor.workspace.score') }} {{ Math.round(item.request.decision.score * 100) }}%</p>
          <p v-if="'reason' in item.request.decision">{{ item.request.decision.reason }}</p>
          <p v-if="item.request.decision.kind === 'revision'">{{ item.request.decision.new_due_at }}</p>
          <p v-if="item.request.draft.private_note">{{ $t('instructor.workspace.privateNote') }} · {{ item.request.draft.private_note }}</p>
          <AppButton v-if="review.capabilities.can_manage_staff && review.conflict_ids.includes(item.request.operation_id)" :disabled="busy || !resolutionReason.trim()" @click="update({ kind: 'resolve', operation_id: item.request.operation_id, version: review.decision_version, reason: resolutionReason })">{{ $t('instructor.workspace.resolve') }}</AppButton>
        </article>
        <p v-for="(note, i) in review.notes" :key="i">{{ $t('instructor.workspace.privateNote') }} · {{ staffNames.nameOf(note.author_did) }} · {{ note.disputed_at }} {{ note.text }}</p>
      </section>
    </template>
  </div>
</template>

<style scoped>
@reference "../../assets/css/main.css";
.review-card { @apply grid min-w-0 gap-3 rounded-xl border border-border bg-card p-4; overflow-wrap: anywhere; }
.review-card.hidden { display: none; }
@media (min-width: 48rem) { .review-card.hidden { display: grid; } }
h2 { @apply text-base font-semibold; }
label { @apply grid gap-1 text-sm; }
input, select { @apply w-full min-w-0 rounded-lg border border-border bg-background p-2 text-foreground; }
</style>
