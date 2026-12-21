// Course notes — the learner's universal notebook across courses, lessons,
// sub-screens, and video timestamps.
//
// `revision` moves whenever a note is added, edited, or deleted anywhere in
// the app, so an open course player or notebook refreshes automatically.

import { ref } from 'vue'

import { useLocalApi } from './useLocalApi'
import type { CourseNote, CreateCourseNoteRequest } from '@/types'

const revision = ref(0)

export function useCourseNotes() {
  const { invoke } = useLocalApi()

  function list(courseId: string): Promise<CourseNote[]> {
    return invoke<CourseNote[]>('course_notes_list', { courseId })
  }

  function listAll(): Promise<CourseNote[]> {
    return invoke<CourseNote[]>('course_notes_list_all')
  }

  async function create(req: CreateCourseNoteRequest): Promise<CourseNote> {
    const note = await invoke<CourseNote>('course_note_create', { req })
    revision.value++
    return note
  }

  async function update(noteId: string, title: string | null, body: string): Promise<CourseNote> {
    const note = await invoke<CourseNote>('course_note_update', { noteId, title, body })
    revision.value++
    return note
  }

  async function remove(noteId: string): Promise<void> {
    await invoke('course_note_delete', { noteId })
    revision.value++
  }

  /** Copies a saved chat note into the course of the lesson it cites. */
  async function saveFromChat(artifactId: string): Promise<CourseNote> {
    const note = await invoke<CourseNote>('chat_save_course_note', { artifactId })
    revision.value++
    return note
  }

  return { revision, list, listAll, create, update, remove, saveFromChat }
}
