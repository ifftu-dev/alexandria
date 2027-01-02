<script setup lang="ts">
// The notebook: every note, found and written in one place, and the questions
// made from them. The note on show is in the address, so Back works.
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { AppButton, AppModal, ConfirmDialog, EmptyState } from '@/components/ui'
import NoteCapture from '@/components/notes/NoteCapture.vue'
import NoteEditor from '@/components/notes/NoteEditor.vue'
import NoteIcon from '@/components/notes/NoteIcon.vue'
import NoteList from '@/components/notes/NoteList.vue'
import NoteVersions from '@/components/notes/NoteVersions.vue'
import MakeQuestion from '@/components/notes/MakeQuestion.vue'
import RecallCards from '@/components/notes/RecallCards.vue'
import NotebookShare from '@/components/guardian/NotebookShare.vue'
import NotebookTransparency from '@/components/guardian/NotebookTransparency.vue'
import StudyPlan from '@/components/learn/StudyPlan.vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useGuardian } from '@/composables/useGuardian'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import { useNotes } from '@/composables/useNotes'
import { usePhoneLayout } from '@/composables/usePhoneLayout'
import type { Note, NoteFilter, NoteOrder, NotesOverview, NoteSummary } from '@/types'
import { noteErrorKey, notesPaused } from '@/utils/noteErrors'

type Dialog =
  | { kind: 'new' | 'review' | 'family' | 'lessonQuestion' }
  | { kind: 'ask', note: Note, passage: string }
  | { kind: 'file' | 'more' | 'versions', note: Note }

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const notes = useNotes()
const notebook = useLearnerNotebook()
const chat = useChat()
const { restricted: chatRestricted } = useChatAvailability()
const { guardians, loaded: guardiansLoaded, refreshLinks } = useGuardian()
const { isMinor } = useAccountStatus()
const phone = usePhoneLayout()

const text = (key: string) => typeof route.query[key] === 'string' ? route.query[key] : ''
const selected = computed(() => text('note') || null)
const studyPlan = computed(() => text('view') === 'plan')
/** The lesson the learner came from, which a question can be about. */
const lesson = computed(() => text('course') && text('element') ? { courseId: text('course'), elementId: text('element') } : null)
const guarded = computed(() => isMinor.value || guardians.value.length > 0)

const root = ref<HTMLElement | null>(null)
const overview = ref<NotesOverview | null>(null)
const list = ref<NoteSummary[]>([])
const cursor = ref<string | null>(null)
const due = ref(0)
const filter = ref<NoteFilter>(text('course') ? { kind: 'course', course_id: text('course') } : { kind: 'all' })
const order = ref<NoteOrder>('recent')
const query = ref('')
const loading = ref(true)
const paused = ref(false)
const error = ref('')
const dialog = ref<Dialog | null>(null)
const message = ref<{ text: string, undo?: string } | null>(null)
const emptying = ref(false)
const deleting = ref<Note | null>(null)
const target = ref('')

const courses = computed(() => overview.value?.courses.map(c => ({ id: c.course_id, title: c.title })) ?? [])
const empty = computed(() => overview.value !== null && !overview.value.all && !overview.value.trash)

// ── Reading the list ────────────────────────────────────────────────

function failed(e: unknown) {
  paused.value = notesPaused(e)
  error.value = paused.value ? '' : t(noteErrorKey(e))
}

let loads = 0
/** Reads the list again from its start, as far down as the learner had got. False when a later read took over or it failed. */
async function load(): Promise<boolean> {
  const turn = ++loads
  const wanted = list.value.length
  loading.value = true
  try {
    const counts = await notes.overview()
    const found: NoteSummary[] = []
    let from: string | null = null
    do {
      const page = await notes.page({ filter: filter.value, order: order.value, query: query.value, cursor: from })
      found.push(...page.notes)
      from = page.next_cursor
    } while (from && found.length < wanted)
    const questions = await notebook.questions()
    if (turn !== loads) return false
    overview.value = counts
    list.value = found
    cursor.value = from
    due.value = questions.filter(q => Date.parse(q.due_at) <= Date.now()).length
    paused.value = false
    error.value = ''
    return true
  } catch (e) {
    if (turn === loads) failed(e)
    return false
  } finally {
    if (turn === loads) loading.value = false
  }
}

async function more() {
  if (loading.value || !cursor.value) return
  const turn = ++loads
  loading.value = true
  try {
    const page = await notes.page({ filter: filter.value, order: order.value, query: query.value, cursor: cursor.value })
    if (turn !== loads) return
    list.value = [...list.value, ...page.notes]
    cursor.value = page.next_cursor
  } catch (e) {
    if (turn === loads) failed(e)
  } finally {
    if (turn === loads) loading.value = false
  }
}

/** The note just written or taken out of Trash. It stays on show even when the list doesn't reach it. */
let chosen = ''

/** With both panes in view there is always a note to read, when there is one. */
async function showFirst() {
  if (!phone.value && !studyPlan.value) await open(list.value[0]?.id ?? null, true)
}

watch([filter, order, query], async () => {
  list.value = []
  const shown = selected.value
  if (!await load() || selected.value !== shown || shown === chosen) return
  if (!list.value.some(note => note.id === shown)) await showFirst()
})
watch(notes.revision, () => void load())
watch(studyPlan, (now) => { if (!now && !selected.value) void showFirst() })

// Notes written on another device arrive while this one is out of sight.
onMounted(async () => {
  window.addEventListener('focus', notes.reread)
  if (!guardiansLoaded.value) void refreshLinks()
  await load()
  if (!selected.value) await showFirst()
})
onBeforeUnmount(() => window.removeEventListener('focus', notes.reread))

/** The room the page has, whatever bars and banners the window shows. */
const room = ref(0)
let resize: ResizeObserver | undefined
onMounted(() => {
  const main = scroller()
  const page = root.value?.parentElement
  if (!main || !page || typeof ResizeObserver === 'undefined') return
  const padding = getComputedStyle(page)
  resize = new ResizeObserver(() => {
    room.value = main.clientHeight - parseFloat(padding.paddingTop) - parseFloat(padding.paddingBottom)
  })
  resize.observe(main)
})
onBeforeUnmount(() => resize?.disconnect())

// ── Moving between notes ────────────────────────────────────────────

/** Where the list was scrolled to on a phone, where the note takes its place. */
let listTop = 0
const scroller = () => root.value?.closest('main') ?? null

async function open(id: string | null, replace = false) {
  if (id === selected.value) return
  if (phone.value && id && !selected.value) listTop = scroller()?.scrollTop ?? 0
  const to = { query: { ...route.query, note: id ?? undefined, view: undefined } }
  await (replace || !phone.value ? router.replace(to) : router.push(to))
}
watch(selected, async (now) => {
  await nextTick()
  if (phone.value) scroller()?.scrollTo?.(0, now ? 0 : listTop)
})

function back() {
  const previous: unknown = window.history.state?.back
  if (typeof previous === 'string' && previous.startsWith(route.path)) router.back()
  else void open(null, true)
}

/** The note on show left the list: shows the one that took its place. */
async function leave(id: string) {
  const at = list.value.findIndex(note => note.id === id)
  await load()
  if (selected.value !== id) return
  if (phone.value) back()
  else await open((list.value[at] ?? list.value[list.value.length - 1])?.id ?? null, true)
}

async function missing(e: unknown) {
  if (notesPaused(e)) failed(e)
  else if (selected.value) await open(null, true).then(showFirst)
}

// ── Acting on a note ────────────────────────────────────────────────

const title = computed(() => {
  switch (dialog.value?.kind) {
    case 'new': return t('notes.new')
    case 'file': return t('notes.file.title')
    case 'more': return t('notes.editor.more')
    case 'ask':
    case 'lessonQuestion': return t('notes.editor.makeQuestion')
    case 'review': return t('notes.review')
    case 'versions': return t('notes.conflict.title')
    case 'family': return t('notes.family.title')
    default: return ''
  }
})

async function attempt(action: () => Promise<void>) {
  message.value = null
  try {
    await action()
  } catch (e) {
    dialog.value = null
    failed(e)
  }
}

async function created(note: Note) {
  chosen = note.id
  dialog.value = null
  query.value = ''
  if (filter.value.kind !== 'all' && !(filter.value.kind === 'course' && filter.value.course_id === note.course_id)) filter.value = { kind: 'all' }
  await open(note.id)
}

function startFiling(note: Note) {
  target.value = note.course_id ?? ''
  dialog.value = { kind: 'file', note }
}
const file = (note: Note) => attempt(async () => {
  const filed = await notes.file(note.id, target.value || null)
  dialog.value = null
  message.value = { text: t('notes.file.done', { place: filed.course_title ?? t('notes.inbox') }) }
})

const trash = (note: Note) => attempt(async () => {
  dialog.value = null
  await notes.trash(note.id)
  message.value = { text: t('notes.trashing.moved'), undo: note.id }
  await leave(note.id)
})
const restore = (id: string) => attempt(async () => {
  await notes.restore(id)
  chosen = id
  query.value = ''
  filter.value = { kind: 'all' }
  message.value = { text: t('notes.trashing.restored') }
  await open(id, true)
})
const deleteForever = (note: Note) => attempt(async () => {
  deleting.value = null
  await notes.deleteForever(note.id)
  await leave(note.id)
})
const emptyTrash = () => attempt(async () => {
  emptying.value = false
  await open(null, true)
  await notes.emptyTrash()
})
const exportTo = (id: string | null) => attempt(async () => {
  dialog.value = null
  if (await notes.exportTo(id)) message.value = { text: t('notes.export.done') }
})
function toChat(note: Note) {
  dialog.value = null
  void chat.attachNote(note.id)
}
function courseToChat() {
  if (filter.value.kind === 'course') void chat.attachNotebook(filter.value.course_id)
}

/** What a question made from a note is about: the chosen words, or its first line. */
const answerFor = (note: Note, passage: string) => passage || (note.body.split('\n').find(line => line.trim()) ?? '').replace(/^[#>\s-]+/, '')

async function questionSaved() {
  dialog.value = null
  message.value = { text: t('notes.recall.saved') }
  await load()
}
async function settled(note: Note) {
  dialog.value = null
  await open(note.id, true)
}
</script>

<template>
  <div ref="root" class="notebook flex flex-col gap-4" :class="{ detail: selected, plan: studyPlan }" :style="room ? { '--room': `${room}px` } : undefined" data-testid="notebook">
    <header class="head flex flex-wrap items-center justify-between gap-2">
      <h1 class="page-title max-md:sr-only">{{ t('notes.notebook') }}</h1>
      <div v-if="!paused" class="flex flex-wrap items-center gap-2 max-md:w-full">
        <AppButton variant="ghost" size="sm" data-testid="study-plan" @click="router.push({ query: studyPlan ? {} : { view: 'plan' } })">{{ studyPlan ? t('notes.title') : t('notes.studyPlan') }}</AppButton>
        <AppButton variant="outline" size="sm" class="max-md:ms-auto" data-testid="review" @click="dialog = { kind: 'review' }">{{ due ? t('notes.reviewDue', { count: due }) : t('notes.review') }}</AppButton>
        <AppButton v-if="!studyPlan" size="sm" data-testid="new-note" @click="dialog = { kind: 'new' }"><NoteIcon name="plus" />{{ t('notes.new') }}</AppButton>
      </div>
    </header>

    <EmptyState v-if="paused" illustration="books" data-testid="notes-paused" :title="t('notes.paused.title')" :description="t('notes.paused.body')" />
    <StudyPlan v-else-if="studyPlan" :guarded="guarded" @reviewed="load" />
    <template v-else>
      <div v-if="guarded" class="family flex flex-wrap items-center gap-3 rounded-lg bg-primary/8 p-3 text-sm text-primary-text">
        <NoteIcon name="lock" /><span class="me-auto">{{ t('notes.family.banner') }}</span>
        <button type="button" class="font-semibold hover:underline" @click="dialog = { kind: 'family' }">{{ t('learn.notebook.who') }}</button>
      </div>
      <div v-if="lesson" class="family flex flex-wrap items-center justify-between gap-3 rounded-lg bg-muted p-3 text-sm">
        <span>{{ t('notes.recall.aboutLesson') }}</span>
        <AppButton size="sm" variant="outline" data-testid="lesson-question" @click="dialog = { kind: 'lessonQuestion' }">{{ t('notes.editor.makeQuestion') }}</AppButton>
      </div>
      <div v-if="message" role="status" class="flex items-center gap-3 rounded-lg bg-muted px-3 py-2 text-sm">
        {{ message.text }}
        <button v-if="message.undo" type="button" class="font-semibold text-primary-text" @click="restore(message.undo)">{{ t('notes.trashing.undo') }}</button>
        <button type="button" class="ms-auto grid size-8 place-items-center" :aria-label="t('common.actions.close')" @click="message = null">×</button>
      </div>
      <p v-if="error" role="alert" class="flex items-center gap-3 rounded-lg bg-error/10 px-3 py-2 text-sm text-error">
        {{ error }}<AppButton size="sm" variant="outline" class="ms-auto" @click="load">{{ t('common.actions.retry') }}</AppButton>
      </p>

      <EmptyState v-if="empty" illustration="books" data-testid="notes-empty" :title="t('notes.empty.title')" :description="t('notes.empty.body')">
        <template #action><AppButton @click="dialog = { kind: 'new' }">{{ t('notes.empty.write') }}</AppButton></template>
      </EmptyState>
      <div v-else-if="overview" class="panes card min-h-0 flex-1 overflow-hidden p-0">
        <NoteList
          v-model:filter="filter"
          v-model:order="order"
          v-model:query="query"
          class="list"
          :notes="list"
          :overview="overview"
          :selected="selected"
          :loading="loading"
          :more="cursor !== null"
          @select="open($event.id)"
          @more="more"
        >
          <AppButton v-if="filter.kind === 'trash' && overview.trash" size="sm" variant="danger-quiet" @click="emptying = true">{{ t('notes.trashing.empty') }}</AppButton>
          <button
            v-else-if="filter.kind === 'course' && !chatRestricted && list.length"
            type="button"
            class="text-xs font-medium text-primary-text hover:underline"
            data-testid="attach-notebook-chat"
            @click="courseToChat"
          >{{ t('notes.chat.attachCourse') }}</button>
        </NoteList>
        <NoteEditor
          v-if="selected"
          :key="selected"
          class="page"
          :note-id="selected"
          @back="back"
          @ask="(note, passage) => dialog = { kind: 'ask', note, passage }"
          @file="startFiling"
          @more="dialog = { kind: 'more', note: $event }"
          @compare="dialog = { kind: 'versions', note: $event }"
          @restore="restore($event.id)"
          @missing="missing"
        />
        <div v-else class="hidden place-items-center p-8 text-sm text-muted-foreground md:grid">{{ t('notes.choose') }}</div>
      </div>
    </template>

    <AppModal :open="dialog !== null" phone-sheet :title="title" :max-width="dialog?.kind === 'family' || dialog?.kind === 'versions' ? '42rem' : undefined" @close="dialog = null">
      <NoteCapture v-if="dialog?.kind === 'new'" :courses="courses" :course-id="filter.kind === 'course' ? filter.course_id : null" @saved="created" />
      <form v-else-if="dialog?.kind === 'file'" class="space-y-4" @submit.prevent="file(dialog.note)">
        <select v-model="target" class="input w-full" data-testid="file-target" :aria-label="t('notes.capture.saveTo')">
          <option value="">{{ t('notes.inbox') }}</option>
          <option v-for="c in courses" :key="c.id" :value="c.id">{{ c.title }}</option>
        </select>
        <AppButton type="submit" :disabled="target === (dialog.note.course_id ?? '')">{{ t('notes.file.move') }}</AppButton>
      </form>
      <div v-else-if="dialog?.kind === 'more'" class="actions">
        <button v-if="dialog.note.trashed_at" type="button" class="text-error" @click="deleting = dialog.note; dialog = null">{{ t('notes.trashing.deleteForever') }}</button>
        <template v-else>
          <button type="button" @click="startFiling(dialog.note)">{{ t('notes.file.title') }}</button>
          <button v-if="!chatRestricted" type="button" @click="toChat(dialog.note)">{{ t('notes.chat.attach') }}</button>
          <button v-if="guarded" type="button" @click="dialog = { kind: 'family' }">{{ t('learn.notebook.show') }}</button>
          <button type="button" data-testid="note-export" @click="exportTo(dialog.note.id)">{{ t('notes.export.one') }}</button>
          <button type="button" @click="exportTo(null)">{{ t('notes.export.all') }}</button>
          <button type="button" class="text-error" data-testid="note-trash" @click="trash(dialog.note)">{{ t('notes.trashing.move') }}</button>
        </template>
      </div>
      <MakeQuestion v-else-if="dialog?.kind === 'ask'" :note-id="dialog.note.id" :answer="answerFor(dialog.note, dialog.passage)" @saved="questionSaved" />
      <MakeQuestion v-else-if="dialog?.kind === 'lessonQuestion' && lesson" :course-id="lesson.courseId" :element-id="lesson.elementId" @saved="questionSaved" />
      <RecallCards v-else-if="dialog?.kind === 'review'" @done="dialog = null" @reviewed="load" />
      <NoteVersions v-else-if="dialog?.kind === 'versions'" :note="dialog.note" @settled="settled" />
      <div v-else-if="dialog?.kind === 'family'" class="space-y-4"><NotebookTransparency /><NotebookShare :lesson-id="text('element')" /></div>
    </AppModal>
    <ConfirmDialog
      :open="emptying"
      :title="t('notes.trashing.emptyTitle')"
      :message="t('notes.trashing.foreverBody')"
      :confirm-label="t('notes.trashing.empty')"
      confirm-variant="danger"
      @confirm="emptyTrash"
      @cancel="emptying = false"
    />
    <ConfirmDialog
      :open="deleting !== null"
      :title="t('notes.trashing.deleteTitle')"
      :message="t('notes.trashing.foreverBody')"
      :confirm-label="t('notes.trashing.deleteForever')"
      confirm-variant="danger"
      @confirm="deleting && deleteForever(deleting)"
      @cancel="deleting = null"
    />
  </div>
</template>

<style scoped>
.actions > button, .actions > template > button { display: block; width: 100%; min-height: 44px; padding: 10px 12px; border-radius: 10px; text-align: start; font-size: 14px; }
.actions > button:hover { background: var(--app-muted); }
@media (min-width: 768px) {
  /* The two panes fill the window below the heading and scroll on their own. */
  .notebook:not(.plan) { height: var(--room, calc(100dvh - 132px)); min-height: 460px; }
  .panes { display: grid; grid-template-columns: clamp(285px, 25vw, 385px) minmax(0, 1fr); }
  .list { border-inline-end: 1px solid var(--app-border); }
}
@media (max-width: 767px) {
  .panes { overflow: clip; }
  .detail .list, .detail .head, .detail .family { display: none; }
}
</style>
