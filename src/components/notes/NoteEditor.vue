<script setup lang="ts">
// One note, read as written out or edited as plain Markdown. Changes save
// themselves. Each editor belongs to one note: give it the note's id as key.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import CourseThumb from '@/components/course/CourseThumb.vue'
import { notePlace, noteSource, useNotes } from '@/composables/useNotes'
import { refusedTexts } from '@/composables/useNoteDrafts'
import type { Note } from '@/types'
import { vFormulas } from '@/utils/formulas'
import { renderNote } from '@/utils/markdown'
import { noteErrorKey } from '@/utils/noteErrors'
import NoteIcon from './NoteIcon.vue'

const props = defineProps<{ noteId: string }>()
const emit = defineEmits<{
  back: []
  ask: [note: Note, passage: string]
  file: [note: Note]
  more: [note: Note]
  compare: [note: Note]
  restore: [note: Note]
  /** The note can't be shown: it is gone, or notes are closed. */
  missing: [error: unknown]
}>()

const MAX_LENGTH = 32_000
const AUTOSAVE_MS = 600

const { t } = useI18n()
const notes = useNotes()
const note = ref<Note | null>(null)
const title = ref('')
const body = ref('')
const writing = ref(false)
const passage = ref('')
const state = ref<'saved' | 'saving' | 'empty' | 'failed'>('saved')
const error = ref('')
const paper = ref<HTMLElement | null>(null)
const source = ref<HTMLTextAreaElement | null>(null)

const html = computed(() => renderNote(body.value))
const place = computed(() => note.value && noteSource(note.value))
const left = computed(() => MAX_LENGTH - body.value.length)

/** The text last sent to be saved, or read. */
let stored = { title: '', body: '' }
let timer: ReturnType<typeof setTimeout> | undefined
let storing = false
let queue = Promise.resolve()

const unsaved = () => title.value !== stored.title || body.value !== stored.body

function show(loaded: Note) {
  note.value = loaded
  stored = { title: loaded.title ?? '', body: loaded.body }
  title.value = stored.title
  body.value = stored.body
}

async function load() {
  try {
    const loaded = await notes.get(props.noteId)
    // Typing that began meanwhile stays; saving it keeps what arrived too.
    if (unsaved()) return
    // The backend trims what it stores; the text as typed stays under the cursor.
    if (note.value?.title === loaded.title && note.value.body === loaded.body) note.value = loaded
    else show(loaded)
  } catch (e) {
    emit('missing', e)
  }
}
onMounted(async () => {
  await load()
  const refused = refusedTexts.get(props.noteId)
  if (!refused || !note.value) return
  title.value = refused.title
  body.value = refused.body
  writing.value = true
  await save()
})
watch(notes.revision, () => { if (!unsaved() && !storing) void load() })

function edited() {
  state.value = 'saving'
  clearTimeout(timer)
  timer = setTimeout(() => void save(), AUTOSAVE_MS)
}

/** Saves one after another: each starts from what the one before it stored. */
function save(): Promise<void> {
  clearTimeout(timer)
  return queue = queue.then(store)
}

async function store() {
  if (!note.value) return
  if (!unsaved()) {
    refusedTexts.delete(props.noteId)
    return
  }
  if (!body.value.trim()) {
    state.value = 'empty'
    return
  }
  const sent = { title: title.value, body: body.value }
  state.value = 'saving'
  storing = true
  try {
    note.value = await notes.update(props.noteId, sent.title.trim() || null, sent.body, note.value.updated_at)
    stored = sent
    refusedTexts.delete(props.noteId)
    error.value = ''
    if (!unsaved()) state.value = 'saved'
  } catch (e) {
    refusedTexts.set(props.noteId, sent)
    state.value = 'failed'
    error.value = t(noteErrorKey(e))
  } finally {
    storing = false
  }
}
onBeforeUnmount(() => void save())

async function write() {
  writing.value = true
  passage.value = ''
  await nextTick()
  // A phone keeps its keyboard down until the learner taps into the text.
  if (window.matchMedia?.('(min-width: 768px)').matches) {
    source.value?.focus({ preventScroll: true })
    source.value?.setSelectionRange(0, 0)
  }
}

async function preview() {
  writing.value = false
  passage.value = ''
  await save()
}

/** Puts marks around the selected text, or where the cursor is. */
function wrap(before: string, after = '') {
  const area = source.value
  if (!area) return
  const { selectionStart: start, selectionEnd: end } = area
  area.setRangeText(before + area.value.slice(start, end) + after, start, end, 'end')
  body.value = area.value
  area.focus()
  area.setSelectionRange(start + before.length, end + before.length)
  edited()
}

const TOOLS = [
  { label: 'notes.editor.heading', text: 'H2', marks: ['## '] },
  { label: 'notes.editor.bold', text: 'B', marks: ['**', '**'] },
  { label: 'notes.editor.checklist', text: '☑', marks: ['- [ ] '] },
  { label: 'notes.editor.code', text: '</>', marks: ['```\n', '\n```'] },
  { label: 'notes.editor.formula', text: '∑', marks: ['$', '$'] },
] as const

function selectedInSource() {
  const area = source.value
  passage.value = area ? area.value.slice(area.selectionStart, area.selectionEnd).trim() : ''
}
function selectedOnPaper() {
  const selection = window.getSelection()
  passage.value = selection?.anchorNode && paper.value?.contains(selection.anchorNode) ? selection.toString().trim() : ''
}

async function pin() {
  if (!note.value) return
  await save()
  try {
    note.value = await notes.pin(props.noteId, !note.value.pinned)
  } catch (e) {
    error.value = t(noteErrorKey(e))
  }
}

/** Runs one of the page's actions on the note once its text is stored. */
async function act(event: 'file' | 'more' | 'compare') {
  await save()
  if (!note.value) return
  if (event === 'file') emit('file', note.value)
  else if (event === 'more') emit('more', note.value)
  else emit('compare', note.value)
}
async function ask() {
  const chosen = passage.value
  await save()
  if (note.value) emit('ask', note.value, chosen)
}
</script>

<template>
  <section v-if="note" class="flex min-h-0 min-w-0 flex-col" data-testid="note-editor" :aria-label="note.heading">
    <div class="actions flex items-center gap-2 border-b border-border px-3 py-2 md:px-5 md:py-3">
      <button type="button" class="flex min-h-11 items-center gap-1 pe-2 text-sm font-medium text-primary-text md:hidden" data-testid="note-back" @click="emit('back')">
        <NoteIcon name="back" class="rtl:rotate-180" />{{ t('notes.title') }}
      </button>
      <span role="status" class="hidden text-xs text-muted-foreground md:inline" :class="{ '!text-error': state === 'failed' }">
        {{ note.trashed_at ? t('notes.editor.inTrash') : t(`notes.editor.${state}`) }}
      </span>
      <div class="ms-auto flex items-center gap-1.5">
        <AppButton v-if="note.trashed_at" size="sm" @click="emit('restore', note)">{{ t('notes.editor.restore') }}</AppButton>
        <template v-else>
          <AppButton v-if="!note.course_id" class="max-sm:hidden" variant="outline" size="sm" data-testid="note-file" @click="act('file')">{{ t('notes.editor.file') }}</AppButton>
          <AppButton v-if="!writing" variant="outline" size="sm" data-testid="note-write" @click="write"><NoteIcon name="write" class="hidden md:block" />{{ t('notes.editor.write') }}</AppButton>
          <AppButton v-else variant="outline" size="sm" data-testid="note-preview" @click="preview">{{ t('notes.editor.preview') }}</AppButton>
          <AppButton size="sm" data-testid="note-ask" @mousedown.prevent @click="ask">
            <span class="max-sm:hidden">{{ passage ? t('notes.editor.askAboutThis') : t('notes.editor.makeQuestion') }}</span>
            <span class="sm:hidden">{{ t('notes.recall.question') }}</span>
          </AppButton>
        </template>
        <button type="button" class="grid size-10 place-items-center rounded-lg text-foreground hover:bg-muted" data-testid="note-more" :aria-label="t('notes.editor.more')" @click="act('more')">
          <NoteIcon name="more" class="size-5" />
        </button>
      </div>
    </div>
    <div class="min-h-0 flex-1 overscroll-contain md:overflow-y-auto">
      <div class="inner mx-auto flex min-h-full max-w-[78ch] flex-col">
        <div v-if="note.conflict_of && !note.trashed_at" class="mb-5 flex flex-wrap items-center justify-between gap-2 rounded-lg bg-warning/10 p-3 text-sm text-foreground" data-testid="note-conflict">
          <span>{{ t('notes.conflict.banner') }}</span>
          <AppButton size="sm" variant="outline" @click="act('compare')">{{ t('notes.conflict.compare') }}</AppButton>
        </div>
        <div class="flex items-center gap-3 text-xs text-muted-foreground">
          <CourseThumb v-if="note.course_id" class="w-14" :course="{ id: note.course_id }" />
          <NoteIcon v-else name="inbox" />
          <div class="min-w-0">
            <p class="truncate">{{ note.course_title ?? t('notes.inbox') }}</p>
            <router-link v-if="place" :to="place" class="mt-1 block truncate font-medium text-primary-text hover:underline">
              {{ note.video_timestamp_seconds !== null ? '▶' : '§' }} {{ notePlace(note) || note.source_course_title }}
            </router-link>
          </div>
          <button
            v-if="!note.trashed_at"
            type="button"
            class="ms-auto grid size-10 shrink-0 place-items-center rounded-lg hover:bg-muted"
            :class="{ 'text-primary-text': note.pinned }"
            :aria-pressed="note.pinned"
            :aria-label="note.pinned ? t('notes.editor.unpin') : t('notes.editor.pin')"
            @click="pin"
          >
            <NoteIcon name="pin" />
          </button>
        </div>
        <p v-if="error" role="alert" class="mt-3 text-sm text-error">{{ error }}</p>
        <template v-if="writing && !note.trashed_at">
          <input
            v-model="title"
            class="heading w-full bg-transparent outline-none placeholder:text-muted-foreground"
            maxlength="200"
            dir="auto"
            :aria-label="t('notes.editor.title')"
            :placeholder="t('notes.editor.untitled')"
            @input="edited"
            @blur="save"
          >
          <div class="flex flex-wrap items-center border-y border-border text-sm" role="toolbar" :aria-label="t('notes.editor.format')">
            <button
              v-for="tool in TOOLS"
              :key="tool.label"
              type="button"
              class="min-h-10 min-w-10 rounded-md px-2 hover:bg-muted"
              :class="{ 'font-bold': tool.text === 'B' }"
              :aria-label="t(tool.label)"
              :title="t(tool.label)"
              @mousedown.prevent
              @click="wrap(tool.marks[0], tool.marks[1])"
            >{{ tool.text }}</button>
            <span v-if="left < 2000" class="ms-auto text-xs text-muted-foreground">{{ t('notes.editor.left', { count: left }) }}</span>
          </div>
          <textarea
            ref="source"
            v-model="body"
            class="source w-full flex-1 resize-none bg-transparent outline-none"
            dir="auto"
            :maxlength="MAX_LENGTH"
            :aria-label="t('notes.editor.text')"
            data-testid="note-source"
            @input="edited"
            @blur="save"
            @select="selectedInSource"
            @keydown.esc.stop="preview"
          />
        </template>
        <template v-else>
          <h2 class="heading break-words" dir="auto" data-selectable>{{ title || note.heading }}</h2>
          <div
            ref="paper"
            v-formulas="html"
            class="writing prose max-w-none dark:prose-invert"
            dir="auto"
            data-testid="note-paper"
            @mouseup="selectedOnPaper"
            @touchend="selectedOnPaper"
            @keyup="selectedOnPaper"
            v-html="html"
          />
        </template>
      </div>
    </div>
  </section>
</template>

<style scoped>
.inner { padding: clamp(16px, 3vw, 54px); overflow-wrap: anywhere; }
.heading { font-size: clamp(24px, 2.1vw, 34px); line-height: 1.22; font-weight: 680; letter-spacing: -0.035em; margin: 22px 0 16px; }
.writing, .source { font-size: 16px; line-height: 1.78; }
.source { min-height: 235px; padding-block: 14px; }
.writing :deep(pre) { white-space: pre-wrap; overflow-wrap: anywhere; }
.writing :deep(li:has([data-task])) { list-style: none; margin-inline-start: -1.25em; }
.writing :deep(table) { display: block; max-width: 100%; overflow-x: auto; }
@media (max-width: 767px) {
  .source { min-height: 52dvh; }
  .actions { position: sticky; top: 0; z-index: 2; background: var(--app-card); border-start-start-radius: inherit; border-start-end-radius: inherit; }
}
</style>
