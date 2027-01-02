// The learner's notes, across every course and outside them.
//
// `revision` moves whenever a note changes anywhere in the app, so an open
// course player or notebook refreshes automatically.

import { readonly, ref } from 'vue'
import type { RouteLocationRaw } from 'vue-router'

import { useLocalApi } from './useLocalApi'
import type {
  CreateNoteRequest, Note, NoteConflictChoice, NoteSummary, NotesOverview, NotesPage, NotesRequest,
} from '@/types'

const revision = ref(0)

/** Where a note was written; null when it was not written in a lesson or course. */
export function noteSource(note: NoteSummary): RouteLocationRaw | null {
  if (!note.source_course_id) return null
  return {
    name: 'learn',
    params: { id: note.source_course_id },
    query: {
      ...note.element_id ? { element: note.element_id } : {},
      ...note.video_timestamp_seconds !== null ? { t: String(note.video_timestamp_seconds) } : {},
      ...note.anchor_subscreen ? { section: note.anchor_subscreen } : {},
    },
  }
}

export function formatNoteTime(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds))
  const two = (n: number) => String(n).padStart(2, '0')
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  return h > 0 ? `${h}:${two(m)}:${two(total % 60)}` : `${m}:${two(total % 60)}`
}

/** What to call the place in a lesson a note is about, such as "4:12 · Merging two runs". */
export function notePlace(note: NoteSummary): string {
  const at = note.video_timestamp_seconds
  return [at === null ? null : formatNoteTime(at), note.anchor_label ?? note.element_title]
    .filter(Boolean).join(' · ')
}

export function useNotes() {
  const { invoke } = useLocalApi()

  async function changed<T>(result: Promise<T>): Promise<T> {
    const value = await result
    revision.value++
    return value
  }

  return {
    revision: readonly(revision),
    /** Reads notes again everywhere they show, for what another device may have sent. */
    reread: () => { revision.value++ },
    page: (req: NotesRequest) => invoke<NotesPage>('notes_page', { req }),
    overview: () => invoke<NotesOverview>('notes_overview'),
    /** Notes written in a course or filed there, with their text. */
    forCourse: (courseId: string) => invoke<Note[]>('notes_for_course', { courseId }),
    get: (noteId: string) => invoke<Note>('note_get', { noteId }),
    create: (req: CreateNoteRequest) => changed(invoke<Note>('note_create', { req })),
    /** `base` is the `updated_at` of the text being edited, so that a text that arrived meanwhile is kept too. */
    update: (noteId: string, title: string | null, body: string, base: string) =>
      changed(invoke<Note>('note_update', { noteId, title, body, base })),
    /** Files a note in a course; null is the Inbox. */
    file: (noteId: string, courseId: string | null) => changed(invoke<Note>('note_file', { noteId, courseId })),
    pin: (noteId: string, pinned: boolean) => changed(invoke<Note>('note_pin', { noteId, pinned })),
    trash: (noteId: string) => changed(invoke<void>('note_trash', { noteId })),
    restore: (noteId: string) => changed(invoke<Note>('note_restore', { noteId })),
    deleteForever: (noteId: string) => changed(invoke<void>('note_delete_forever', { noteId })),
    emptyTrash: () => changed(invoke<void>('notes_empty_trash')),
    resolve: (noteId: string, choice: NoteConflictChoice) => changed(invoke<Note>('note_resolve', { noteId, choice })),
    /** Saves one note, or all of them, where the learner chooses. False when they cancel. */
    exportTo: (noteId: string | null) => invoke<boolean>('notes_export', { noteId }),
    /** Keeps a saved chat note in the notebook. */
    saveFromChat: (artifactId: string) => changed(invoke<Note>('chat_note_to_notebook', { artifactId })),
  }
}
