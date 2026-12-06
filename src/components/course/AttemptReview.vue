<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, useRouter } from 'vue-router'
import { AppButton, AppTextarea } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import type { IrlDecisionKind, IrlReviewDraft, IrlStaffReview } from '@/types'

const props = defineProps<{ courseId: string; attemptId: string }>()
const { invoke } = useLocalApi()
const router = useRouter()
const review = ref<IrlStaffReview>()
const draft = ref<IrlReviewDraft>()
const error = ref('')
const busy = ref(false)
const nextOwner = ref('')
const reason = ref('')
const resolutionReason = ref('')
const clock = ref<'submitted_at' | 'received_at'>('submitted_at')
const due = ref('')
const manualPercent = computed({
  get: () => Math.round((draft.value?.manual_score ?? 0) * 100),
  set: (percent: number) => { if (draft.value) draft.value.manual_score = percent / 100 },
})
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

function staff(action: object) {
  return invoke<IrlStaffReview>('irl_staff_review', { ...props, action })
}

async function perform(fn: () => Promise<void>) {
  busy.value = true
  error.value = ''
  try { await fn() }
  catch (cause) { error.value = String(cause) }
  finally { busy.value = false }
}

let saved = ''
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
  saved = JSON.stringify(initial)
  draft.value = initial
}

watch(() => JSON.stringify(draft.value), serialized => {
  if (!serialized || serialized === saved || !review.value || review.value.conflicted || closed.value) return
  saved = serialized
  const action = { kind: 'save_draft', draft: JSON.parse(serialized) as IrlReviewDraft }
  writes = writes.then(async () => { await staff(action) }).catch(cause => { error.value = String(cause) })
}, { flush: 'sync' })

onBeforeRouteLeave(() => writes)
onMounted(() => perform(async () => open(await staff({ kind: 'claim' }))))

async function update(action: object) {
  await perform(async () => {
    await writes
    open(await staff(action))
  })
}

async function decide(decision: IrlDecisionKind) {
  await perform(async () => {
    await writes
    if (stale.value) throw new Error('Review the current decision before continuing.')
    const request = { operation_id: crypto.randomUUID(), draft: draft.value, decision }
    const receipt = await invoke<{ conflicted: boolean }>('irl_review_decide', { ...props, request })
    if (receipt.conflicted) error.value = 'Both decisions were preserved for the course author.'
    else await router.push('/instructor/inbox')
  })
}

async function download(position: number) {
  await perform(async () => {
    if (!revision.value) return
    const file = revision.value.files[position]!
    const data = await invoke<string>('irl_review_attachment', { ...props, revision: revision.value.number, position })
    const bytes = Uint8Array.from(atob(data), ch => ch.charCodeAt(0))
    const url = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }))
    const link = document.createElement('a')
    link.href = url
    link.download = file.name
    link.click()
    setTimeout(() => URL.revokeObjectURL(url), 1000)
    if (draft.value) draft.value.viewport = { file: position }
  })
}
</script>

<template>
  <main class="max-w-3xl space-y-4">
    <h1 class="text-2xl font-bold">{{ $t('instructor.submissionReview.title') }}</h1>
    <p v-if="error" role="alert">{{ error }}</p>
    <template v-if="review && draft">
      <p>{{ review.attempt.config.prompt }}</p>
      <p>IRL Review {{ review.attempt.plugin_version }} · Learner {{ review.learner_did }}</p>
      <p>Reviewer {{ review.reviewer_did ?? 'Unassigned' }}</p>
      <fieldset :disabled="busy" class="grid gap-3">
        <label>Evidence revision
          <select v-model="draft.revision">
            <option v-for="rev in review.attempt.revisions" :key="rev.number" :value="rev.number">{{ rev.number }}</option>
          </select>
        </label>
        <template v-if="revision">
          <p>Submitted {{ revision.submitted_at }} · Received {{ revision.received_at }}</p>
          <p>{{ revision.comment }}</p>
          <AppButton variant="outline" v-for="(file, index) in revision.files" :key="index" @click="download(index)">
            {{ file.name }} ({{ file.size }} bytes)
          </AppButton>
        </template>
        <AppButton variant="outline" v-if="stale && !review.conflicted && !closed" @click="draft.base_version = review.decision_version">Use this draft with the current review version</AppButton>
        <template v-if="!review.conflicted && !closed && !stale">
          <label v-for="criterion in rubric" :key="criterion.id">
            {{ criterion.title }} · {{ criterion.description }}
            <select v-model="draft.marks[criterion.id]" @focus="draft.criterion = criterion.id">
              <option v-for="level in criterion.levels" :key="level.id" :value="level.id">{{ level.label }}</option>
            </select>
          </label>
          <label v-if="!rubric.length">Score (%) <input v-model.number="manualPercent" type="number" min="0" max="100"></label>
          <AppTextarea v-model="draft.feedback" label="Learner feedback" />
          <AppTextarea v-model="draft.private_note" label="Private staff note" />
          <AppButton variant="outline" :disabled="!draft.private_note.trim()" @click="update({ kind: 'note', text: draft.private_note })">Add staff note</AppButton>
          <label>New due date <input v-model="due" type="datetime-local"></label>
          <AppButton variant="outline" :disabled="!draft.feedback.trim()" @click="decide({ kind: 'revision', new_due_at: due ? new Date(due).toISOString() : null })">Return for revision</AppButton>
          <AppButton variant="outline" :disabled="score == null" @click="score != null && decide({ kind: 'recommend', score })">Recommend result</AppButton>
          <AppButton variant="outline" v-if="review.capabilities.can_release_grades" :disabled="score == null" @click="score != null && decide({ kind: 'release', score })">Release grade</AppButton>
        </template>
        <label>Reason <input v-model="reason"></label>
        <label>Disputed time
          <select v-model="clock"><option value="submitted_at">Submission time</option><option value="received_at">Staff receipt time</option></select>
        </label>
        <AppButton variant="outline" :disabled="!reason.trim()" @click="update({ kind: 'flag_timestamp', revision: draft.revision, clock, reason })">Flag disputed timestamp</AppButton>
        <AppButton variant="outline" v-if="!closed && !review.conflicted" :disabled="!reason.trim()" @click="decide({ kind: 'escalate', reason })">Escalate to course author</AppButton>
        <template v-if="review.capabilities.can_manage_staff && !closed && !review.conflicted">
          <AppButton variant="outline" v-if="review.reviewer_did !== review.actor_did" @click="update({ kind: 'assign', reviewer_did: review.actor_did })">Take over review</AppButton>
          <label>Assign to staff DID <input v-model="nextOwner"></label>
          <AppButton variant="outline" :disabled="!nextOwner.trim()" @click="update({ kind: 'assign', reviewer_did: nextOwner.trim() })">Assign review</AppButton>
        </template>
        <label v-if="review.conflicted && review.capabilities.can_manage_staff">
          Resolution reason shown to the learner if their feedback changes
          <input v-model="resolutionReason">
        </label>
        <section v-for="item in review.decisions" :key="item.request.operation_id">
          <b>{{ item.request.decision.kind }} · {{ item.reviewer_did }} · Revision {{ item.request.draft.revision }}</b>
          <p>{{ item.request.draft.feedback }}</p>
          <dl v-if="Object.keys(item.request.draft.marks).length">
            <template v-for="(level, criterion) in item.request.draft.marks" :key="criterion">
              <dt>{{ criterion }}</dt><dd>{{ level }}</dd>
            </template>
          </dl>
          <p v-if="'score' in item.request.decision">Score {{ Math.round(item.request.decision.score * 100) }}%</p>
          <p v-if="'reason' in item.request.decision">{{ item.request.decision.reason }}</p>
          <p v-if="item.request.draft.private_note">Private note · {{ item.request.draft.private_note }}</p>
          <AppButton variant="outline" v-if="review.capabilities.can_manage_staff && review.conflict_ids.includes(item.request.operation_id)"
            :disabled="!resolutionReason.trim()" @click="update({ kind: 'resolve', operation_id: item.request.operation_id, version: review.decision_version, reason: resolutionReason })">Resolve using this decision</AppButton>
        </section>
        <p v-for="(note, i) in review.notes" :key="i">
          {{ note.revision == null ? 'Staff note' : 'Timestamp dispute · revision ' + note.revision }} · {{ note.author_did }} · {{ note.disputed_at }} {{ note.text }}
        </p>
      </fieldset>
    </template>
  </main>
</template>

<style scoped>
label { display: grid; gap: .25rem; }
input, select { border: 1px solid var(--color-border); border-radius: .375rem; padding: .45rem; }

</style>
