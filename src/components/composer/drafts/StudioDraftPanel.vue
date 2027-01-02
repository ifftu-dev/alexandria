<script setup lang="ts">
// The review panel for one author's draft (a run with `draft` set).
//
// Prepared or failed: where the request goes and what it sends, then Ask
// (or Try again) and Discard. Review: the draft labelled machine-made, with
// Keep, Edit and Discard; Edit turns the body into fields and Keep keeps the
// edited text. Applied: the draft is course content, reviewed, with Undo.
// The panel never edits the course itself: every action is a backend
// command, and `changed` hands the parent the draft as stored (null once
// discarded). The parent passes `draftDirty` while the element editor has
// unsaved changes, which holds Keep and Undo back.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton } from '@/components/ui'
import DraftImageDescriptionBody from './DraftImageDescriptionBody.vue'
import DraftSummaryBody from './DraftSummaryBody.vue'
import DraftQuizBody from './DraftQuizBody.vue'
import DraftHintLadderBody from './DraftHintLadderBody.vue'
import DraftFlashcardsBody from './DraftFlashcardsBody.vue'
import DraftPlanBody from './DraftPlanBody.vue'
import DraftActivityBody from './DraftActivityBody.vue'
import { draftDestination } from './destination'
import type {
  DraftContent,
  DraftFlashcards,
  DraftHintLadder,
  DraftKind,
  DraftLabels,
  DraftQuiz,
  DraftSummary,
  StudioDocument,
  StudioRun,
} from '@/types'

const props = defineProps<{
  draft: StudioDocument<StudioRun>
  elementTitle?: string
  draftDirty?: boolean
}>()
const emit = defineEmits<{ changed: [draft: StudioDocument<StudioRun> | null]; applied: []; close: [] }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const busy = ref(false)
const error = ref('')
const editing = ref(false)
const edited = ref<DraftContent | null>(null)

const status = computed(() => props.draft.value.status)
const meta = computed(() => props.draft.value.draft)
const kind = computed<DraftKind>(() => meta.value?.kind ?? 'summary')
const step = computed(() => props.draft.value.steps[0])
const machine = computed<DraftContent | null>(() => {
  const output = step.value?.output
  if (!output) return null
  try { return JSON.parse(output) as DraftContent } catch { return null }
})
const shown = computed<DraftContent | null>(() => (editing.value ? edited.value : meta.value?.reviewed_output ?? machine.value))
const summaryShown = computed<DraftSummary | null>(() =>
  kind.value === 'summary' && shown.value && 'summary' in shown.value ? shown.value : null,
)
const quizShown = computed<DraftQuiz | null>(() =>
  kind.value === 'quiz' && shown.value && 'questions' in shown.value ? shown.value : null,
)
const hintLadderShown = computed<DraftHintLadder | null>(() =>
  kind.value === 'hint_ladder' && shown.value && 'hints' in shown.value ? shown.value : null,
)
const flashcardsShown = computed<DraftFlashcards | null>(() =>
  kind.value === 'flashcards' && shown.value && 'cards' in shown.value ? shown.value : null,
)
const brief = computed(() => meta.value?.brief ?? null)
const planShown = computed(() => (shown.value && 'suggestions' in shown.value && brief.value?.step === 'plan' ? { value: shown.value, brief: brief.value } : null))
const activityShown = computed(() => (shown.value && 'content' in shown.value && brief.value?.step === 'write' ? { value: shown.value, brief: brief.value } : null))
const keepHelp = computed(() => (activityShown.value?.brief.guide.checked_by === 'instructor' ? 'activity_marked' : kind.value))
const CHECK = 'activity_check: '
const problem = computed(() => {
  const text = error.value || props.draft.value.error || ''
  return text.startsWith(CHECK) ? t('instructor.studio.drafts.activity.checkFailed', { problem: text.slice(CHECK.length) }) : text
})
const destination = computed(() => (step.value ? draftDestination(step.value.connection, t, kind.value) : ''))
const imageDraft = computed(() => meta.value?.kind === 'image_description')
const imagePreview = computed(() => {
  if (!imageDraft.value) return null
  try {
    const value = JSON.parse(props.draft.value.context)
    return typeof value.image === 'string' && value.image.startsWith('data:image/png;base64,') && typeof value.nearby_text === 'string'
      ? { image: value.image as string, text: value.nearby_text as string } : null
  } catch { return null }
})
const label = computed(() => {
  if (!meta.value?.reviewed) return t('instructor.studio.drafts.machineMade')
  return t(meta.value.edited ? 'instructor.studio.drafts.editedReviewed' : 'instructor.studio.drafts.reviewed')
})

watch(() => props.draft.id, () => { editing.value = false; edited.value = null; error.value = '' })

function labels(): DraftLabels {
  const title = props.elementTitle?.trim() ?? ''
  return {
    summary_heading: t('instructor.studio.drafts.summary'),
    key_terms_heading: t('instructor.studio.drafts.keyTerms'),
    ...(kind.value === 'flashcards' && { flashcards_heading: t('instructor.studio.drafts.flashcards') }),
    ...(kind.value === 'quiz' && title && { quiz_title: t('instructor.studio.drafts.quizTitle', { lesson: title }) }),
  }
}

async function act(run: () => Promise<StudioDocument<StudioRun> | null>, after?: (next: StudioDocument<StudioRun> | null) => void) {
  if (busy.value) return
  busy.value = true; error.value = ''
  try {
    const next = await run()
    emit('changed', next)
    after?.(next)
  } catch (e) { error.value = String(e) } finally { busy.value = false }
}

const args = () => ({ runId: props.draft.id, revision: props.draft.revision })
const send = () => act(() => invoke<StudioDocument<StudioRun>>('studio_send_draft', args()))
const discard = () => act(async () => { await invoke<null>('studio_discard_draft', args()); return null })
function keep() {
  const text = JSON.stringify(editing.value ? edited.value : meta.value?.reviewed_output ?? machine.value)
  void act(() => invoke<StudioDocument<StudioRun>>('studio_keep_draft', { ...args(), text, labels: labels() }), () => { editing.value = false; emit('applied') })
}
const writing = ref<number | null>(null)
async function write(index: number, activity: string, goal: string) {
  const connection = step.value?.connection
  if (!connection) return
  writing.value = index
  await act(async () => {
    const made = await invoke<StudioDocument<StudioRun>>('studio_prepare_activity', {
      courseId: props.draft.value.course_id, elementId: props.draft.value.element_id, activity, goal, connectionId: connection.id,
    })
    return ['prepared', 'failed'].includes(made.value.status)
      ? await invoke<StudioDocument<StudioRun>>('studio_send_draft', { runId: made.id, revision: made.revision })
      : made
  })
  writing.value = null
}
const undo = () => act(() => invoke<StudioDocument<StudioRun>>('studio_undo_run', args()), () => emit('applied'))
function startEdit() {
  if (!machine.value) return
  edited.value = structuredClone(machine.value)
  editing.value = true
}
function cancelEdit() { editing.value = false; edited.value = null }
</script>

<template>
  <section
    class="space-y-4 rounded-xl border border-border bg-card p-4 sm:p-5"
    :aria-label="t(imageDraft ? 'instructor.studio.drafts.description' : `instructor.studio.drafts.panelTitles.${kind}`)"
    data-draft-panel
    :data-draft-kind="kind"
    :data-status="status"
  >
    <header class="flex items-start justify-between gap-3">
      <div class="min-w-0">
        <h2 class="font-semibold">{{ t(imageDraft ? 'instructor.studio.drafts.description' : `instructor.studio.drafts.panelTitles.${kind}`) }}</h2>
        <div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-2">
          <span v-if="machine && ['review', 'applied', 'undone'].includes(status)" class="draft-label" :class="{ 'draft-label--reviewed': meta?.reviewed }" data-draft-label>{{ label }}</span>
          <p class="text-xs text-muted-foreground" role="status">{{ t(`instructor.studio.drafts.states.${status}`) }}</p>
        </div>
      </div>
      <AppButton type="button" variant="ghost" size="sm" class="shrink-0" @click="emit('close')">{{ t('common.actions.close') }}</AppButton>
    </header>
    <p v-if="problem" role="alert" class="text-sm text-error">{{ problem }}</p>

    <figure v-if="imagePreview" class="space-y-1">
      <img :src="imagePreview.image" :alt="t('instructor.studio.drafts.imageNumber', { n: (meta?.image_index ?? 0) + 1 })" class="max-h-40 max-w-full object-contain" />
      <figcaption class="whitespace-pre-line break-words text-sm">{{ imagePreview.text }}</figcaption>
    </figure>
    <template v-if="['prepared', 'failed'].includes(status)">
      <div class="rounded-lg bg-primary/5 p-3 text-sm" data-draft-destination>
        <p>{{ destination }}</p>
        <p v-if="imageDraft && step" class="mt-1 break-all text-muted-foreground">{{ step.connection.model }} · {{ step.connection.endpoint }}</p>
      </div>
      <div class="flex flex-wrap gap-2">
        <AppButton type="button" :loading="busy" :disabled="imageDraft && !imagePreview" @click="send">{{ t(status === 'failed' ? 'instructor.studio.drafts.retry' : 'instructor.studio.drafts.ask') }}</AppButton>
        <AppButton type="button" variant="ghost" :disabled="busy" @click="discard">{{ t('instructor.studio.drafts.discard') }}</AppButton>
      </div>
    </template>

    <template v-else-if="planShown">
      <DraftPlanBody :value="planShown.value" :brief="planShown.brief" :destination="destination" :writing="writing" @write="write" />
      <AppButton type="button" variant="ghost" :disabled="busy" @click="discard">{{ t('instructor.studio.drafts.discard') }}</AppButton>
    </template>

    <template v-else-if="shown">
      <form class="space-y-4" @submit.prevent="keep" @keydown.escape.prevent="cancelEdit">
        <DraftSummaryBody v-if="summaryShown" :value="summaryShown" :editing="editing" @update:value="value => { edited = value }" />
        <DraftQuizBody v-else-if="quizShown" :value="quizShown" :editing="editing" @update:value="value => { edited = value }" />
        <DraftHintLadderBody v-else-if="hintLadderShown" :value="hintLadderShown" :editing="editing" @update:value="value => { edited = value }" />
        <DraftFlashcardsBody v-else-if="flashcardsShown" :value="flashcardsShown" :editing="editing" @update:value="value => { edited = value }" />
        <DraftActivityBody v-else-if="activityShown" :key="draft.id" :value="activityShown.value" :brief="activityShown.brief" :editing="editing" @update:value="value => { edited = value }" />
        <DraftImageDescriptionBody v-else-if="imageDraft && 'description' in shown" :value="shown" :editing="editing" @update:value="value => { edited = value }" />
        <template v-if="status === 'review'">
          <p v-if="draftDirty" role="status" class="text-sm text-warning-text">{{ t('instructor.studio.saveLessonFirst') }}</p>
          <p class="text-xs text-muted-foreground">{{ t(imageDraft ? 'instructor.studio.drafts.keepAlt' : `instructor.studio.drafts.keepHelps.${keepHelp}`) }}</p>
          <div class="flex flex-wrap gap-2" data-draft-actions>
            <template v-if="!editing">
              <AppButton type="submit" :loading="busy" :disabled="draftDirty">{{ t('instructor.studio.drafts.keep') }}</AppButton>
              <AppButton type="button" variant="secondary" :disabled="busy" @click="startEdit">{{ t('instructor.studio.drafts.edit') }}</AppButton>
              <AppButton type="button" variant="ghost" :disabled="busy" @click="discard">{{ t('instructor.studio.drafts.discard') }}</AppButton>
            </template>
            <template v-else>
              <AppButton type="submit" :loading="busy" :disabled="draftDirty">{{ t('instructor.studio.drafts.keepEdited') }}</AppButton>
              <AppButton type="button" variant="ghost" :disabled="busy" @click="cancelEdit">{{ t('common.actions.cancel') }}</AppButton>
            </template>
          </div>
        </template>
      </form>
      <div v-if="status === 'applied'" class="flex flex-wrap items-center gap-3">
        <p v-if="!imageDraft" class="text-sm text-muted-foreground">{{ t(`instructor.studio.drafts.keptMessages.${kind}`) }}</p>
        <AppButton type="button" variant="secondary" size="sm" :loading="busy" :disabled="draftDirty" @click="undo">{{ t('instructor.studio.undo') }}</AppButton>
      </div>
    </template>
  </section>
</template>

<style scoped>
.draft-label {
  display: inline-flex;
  align-items: center;
  padding: 0.2rem 0.6rem;
  font-size: 0.75rem;
  font-weight: 500;
  line-height: 1.2;
  white-space: nowrap;
  border-radius: 9999px;
  color: var(--app-warning-text);
  background: color-mix(in srgb, var(--app-warning) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--app-warning) 35%, transparent);
}

.draft-label--reviewed {
  color: var(--app-foreground);
  background: color-mix(in srgb, var(--app-success) 10%, transparent);
  border-color: color-mix(in srgb, var(--app-success) 30%, transparent);
}
</style>
