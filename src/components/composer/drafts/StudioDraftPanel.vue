<script setup lang="ts">
// The review panel for one author's draft (a run with `draft` set).
//
// Prepared or failed: where the request goes and what it sends, then Ask
// (or Try again) and Discard. Review: the draft labelled machine-made, with
// Keep, Edit and Discard; Edit turns the body into fields and Keep keeps the
// edited text. Applied: the draft is lesson content, reviewed, with Undo.
// The panel never edits the lesson itself: every action is a backend
// command, and `changed` hands the parent the draft as stored (null once
// discarded). The parent passes `draftDirty` while the lesson editor has
// unsaved changes, which holds Keep and Undo back.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton } from '@/components/ui'
import DraftSummaryBody from './DraftSummaryBody.vue'
import { draftDestination } from './destination'
import type { DraftLabels, DraftSummary, StudioDocument, StudioRun } from '@/types'

const props = defineProps<{ draft: StudioDocument<StudioRun>; draftDirty?: boolean }>()
const emit = defineEmits<{ changed: [draft: StudioDocument<StudioRun> | null]; applied: []; close: [] }>()
const { t } = useI18n()
const { invoke } = useLocalApi()
const busy = ref(false)
const error = ref('')
const editing = ref(false)
const edited = ref<DraftSummary | null>(null)

const status = computed(() => props.draft.value.status)
const meta = computed(() => props.draft.value.draft)
const step = computed(() => props.draft.value.steps[0])
const machine = computed<DraftSummary | null>(() => {
  const output = step.value?.output
  if (!output) return null
  try { return JSON.parse(output) as DraftSummary } catch { return null }
})
const shown = computed(() => (editing.value ? edited.value : machine.value))
const destination = computed(() => (step.value ? draftDestination(step.value.connection, t) : ''))
const label = computed(() => {
  if (!meta.value?.reviewed) return t('instructor.studio.drafts.machineMade')
  return t(meta.value.edited ? 'instructor.studio.drafts.editedReviewed' : 'instructor.studio.drafts.reviewed')
})

watch(() => props.draft.id, () => { editing.value = false; edited.value = null; error.value = '' })

function labels(): DraftLabels {
  return { summary_heading: t('instructor.studio.drafts.summary'), key_terms_heading: t('instructor.studio.drafts.keyTerms') }
}

async function act(run: () => Promise<StudioDocument<StudioRun> | null>, after?: (next: StudioDocument<StudioRun> | null) => void) {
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
  const text = JSON.stringify(editing.value ? edited.value : machine.value)
  void act(() => invoke<StudioDocument<StudioRun>>('studio_keep_draft', { ...args(), text, labels: labels() }), () => { editing.value = false; emit('applied') })
}
const undo = () => act(() => invoke<StudioDocument<StudioRun>>('studio_undo_run', args()), () => emit('applied'))
function startEdit() {
  if (!machine.value) return
  edited.value = { summary: machine.value.summary, key_terms: machine.value.key_terms.map(item => ({ ...item })) }
  editing.value = true
}
function cancelEdit() { editing.value = false; edited.value = null }
</script>

<template>
  <section class="space-y-4 rounded-xl border border-border bg-card p-4 sm:p-5" :aria-label="t('instructor.studio.drafts.panelTitle')" data-draft-panel :data-status="status">
    <header class="flex items-start justify-between gap-3">
      <div class="min-w-0">
        <h2 class="font-semibold">{{ t('instructor.studio.drafts.panelTitle') }}</h2>
        <div class="mt-1 flex flex-wrap items-center gap-x-3 gap-y-2">
          <span v-if="machine && ['review', 'applied', 'undone'].includes(status)" class="draft-label" :class="{ 'draft-label--reviewed': meta?.reviewed }" data-draft-label>{{ label }}</span>
          <p class="text-xs text-muted-foreground" role="status">{{ t(`instructor.studio.drafts.states.${status}`) }}</p>
        </div>
      </div>
      <AppButton type="button" variant="ghost" size="sm" class="shrink-0" @click="emit('close')">{{ t('common.actions.close') }}</AppButton>
    </header>
    <p v-if="error || draft.value.error" role="alert" class="text-sm text-error">{{ error || draft.value.error }}</p>

    <template v-if="['prepared', 'failed'].includes(status)">
      <p class="rounded-lg bg-primary/5 p-3 text-sm" data-draft-destination>{{ destination }}</p>
      <div class="flex flex-wrap gap-2">
        <AppButton type="button" :loading="busy" @click="send">{{ t(status === 'failed' ? 'instructor.studio.drafts.retry' : 'instructor.studio.drafts.ask') }}</AppButton>
        <AppButton type="button" variant="ghost" :disabled="busy" @click="discard">{{ t('instructor.studio.drafts.discard') }}</AppButton>
      </div>
    </template>

    <template v-else-if="shown">
      <form class="space-y-4" @submit.prevent="keep" @keydown.escape.prevent="cancelEdit">
        <DraftSummaryBody v-if="meta?.kind === 'summary'" :value="shown" :editing="editing" @update:value="value => { edited = value }" />
        <template v-if="status === 'review'">
          <p v-if="draftDirty" role="status" class="text-sm text-warning-text">{{ t('instructor.studio.saveLessonFirst') }}</p>
          <p class="text-xs text-muted-foreground">{{ t('instructor.studio.drafts.keepHelp') }}</p>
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
        <p class="text-sm text-muted-foreground">{{ t('instructor.studio.drafts.kept') }}</p>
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
