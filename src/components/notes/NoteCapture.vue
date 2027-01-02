<script setup lang="ts">
// The one box for a new note, in the notebook and beside a lesson. Nothing is
// required but the text. A draft stays where it was started.
import { computed, nextTick, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import AppButton from '@/components/ui/AppButton.vue'
import { noteDraft, type NotePlace } from '@/composables/useNoteDrafts'
import { formatNoteTime, useNotes } from '@/composables/useNotes'
import { noteErrorKey } from '@/utils/noteErrors'
import type { Note } from '@/types'

/** The lesson beside the box, and where in it the learner is now. */
export interface CaptureSource {
  courseId: string
  elementId: string | null
  title: string
  place: NotePlace | null
}

const props = defineProps<{
  source?: CaptureSource
  /** Where it can be filed, when it is not written beside a lesson. */
  courses?: readonly { id: string, title: string }[]
  courseId?: string | null
  /** Text selected in the lesson. */
  quote?: string
}>()
const emit = defineEmits<{ saved: [note: Note], close: [], quoted: [] }>()

const { t } = useI18n()
const notes = useNotes()
const draft = computed(() => noteDraft(props.source ? `${props.source.courseId}/${props.source.elementId ?? ''}` : ''))
const target = ref(props.courseId ?? '')
const withPlace = ref(true)
const saving = ref(false)
const error = ref('')
const box = ref<HTMLTextAreaElement | null>(null)
/** The lesson plays on while the learner writes; the note stays where it began. */
const place = computed(() => draft.value.text ? draft.value.place : props.source?.place ?? null)
const placeText = computed(() => place.value?.seconds != null ? formatNoteTime(place.value.seconds) : place.value?.label ?? '')

function write(text: string) {
  const entry = draft.value
  if (!entry.text) entry.place = props.source?.place ?? null
  entry.text = text
  if (!text) entry.quote = null
}

onMounted(() => {
  // A phone keeps its keyboard down until the learner asks for it.
  if (window.matchMedia?.('(min-width: 768px)').matches) box.value?.focus()
})

async function addQuote() {
  if (!props.quote) return
  const lines = props.quote.split('\n').map(line => `> ${line}`).join('\n')
  write(`${lines}\n\n${draft.value.text}`)
  draft.value.quote = props.quote
  emit('quoted')
  await nextTick()
  box.value?.focus()
}

async function save() {
  const entry = draft.value
  const body = entry.text.trim()
  if (!body || saving.value) return
  saving.value = true
  error.value = ''
  const at = withPlace.value ? place.value : null
  const video = at?.seconds != null
  try {
    const note = await notes.create({
      body,
      // Beside a lesson the backend files it: in the course being taken, or the Inbox.
      course_id: props.source ? undefined : target.value || null,
      source_course_id: props.source?.courseId,
      element_id: props.source?.elementId,
      video_timestamp_seconds: video ? Math.floor(at.seconds!) : null,
      video_duration_seconds: video ? at.duration : null,
      anchor_subscreen: at?.section,
      anchor_label: at?.label,
      quote: entry.quote?.split('\n').every(line => body.includes(line)) ? entry.quote : null,
    })
    if (entry.text.trim() === body) write('')
    emit('saved', note)
  } catch (e) {
    error.value = t(noteErrorKey(e))
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <form class="space-y-3" data-testid="note-capture" @submit.prevent="save">
    <div v-if="source" class="flex flex-wrap items-center gap-2 text-xs font-medium text-primary-text">
      <button
        v-if="placeText"
        type="button"
        data-testid="note-place"
        class="max-w-full truncate rounded-md bg-primary/10 px-2 py-1 tabular-nums hover:bg-primary/20"
        :aria-label="withPlace ? t('notes.capture.removePlace', { place: placeText }) : t('notes.capture.addPlace', { place: placeText })"
        @click="withPlace = !withPlace"
      >
        {{ withPlace ? `${place?.seconds != null ? '▶' : '§'} ${placeText} ×` : `+ ${placeText}` }}
      </button>
      <span class="min-w-0 truncate">{{ source.title }}</span>
    </div>
    <label v-else class="block text-xs font-medium text-muted-foreground">
      {{ t('notes.capture.saveTo') }}
      <select v-model="target" class="input mt-1 block w-full text-sm text-foreground">
        <option value="">{{ t('notes.inbox') }}</option>
        <option v-for="c in courses" :key="c.id" :value="c.id">{{ c.title }}</option>
      </select>
    </label>
    <button v-if="quote" type="button" data-testid="note-quote" class="block text-start text-sm font-medium text-primary-text hover:underline" @click="addQuote">
      + {{ t('notes.capture.quote') }}
    </button>
    <textarea
      ref="box"
      :value="draft.text"
      class="input block w-full resize-none"
      dir="auto"
      rows="5"
      maxlength="32000"
      :placeholder="t('notes.capture.placeholder')"
      :aria-label="t('notes.capture.label')"
      data-modal-initial-focus
      @input="write(($event.target as HTMLTextAreaElement).value)"
      @keydown.meta.enter.prevent="save"
      @keydown.ctrl.enter.prevent="save"
    />
    <p v-if="error" role="alert" class="text-xs text-error">{{ error }}</p>
    <div class="flex items-center justify-between gap-2">
      <span class="text-xs text-muted-foreground">{{ draft.text ? t('notes.capture.draft') : t('notes.capture.markdown') }}</span>
      <AppButton size="sm" type="submit" :loading="saving" :disabled="!draft.text.trim()">{{ t('notes.capture.save') }}</AppButton>
    </div>
  </form>
</template>
