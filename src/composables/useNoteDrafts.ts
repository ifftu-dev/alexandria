// Notes the learner has started but not saved, one for each place they can
// write in. Kept in memory only, since note text belongs in the encrypted
// profile, and forgotten when the profile locks.

import { reactive } from 'vue'

import { onProfileLocked } from './useProfiles'

/** The exact spot in a lesson a note is about. */
export interface NotePlace {
  seconds: number | null
  duration: number | null
  /** The chapter of a video, or the section of a reading. */
  label: string | null
  section: string | null
}

export interface NoteDraft {
  text: string
  /** Where the learner was when they started writing. */
  place: NotePlace | null
  quote: string | null
}

/** Typing in a stored note that could not be saved, by note id. */
export const refusedTexts = new Map<string, { title: string, body: string }>()
const drafts = new Map<string, NoteDraft>()
onProfileLocked(() => {
  drafts.clear()
  refusedTexts.clear()
})

/** The draft for one place to write; "" is the notebook itself. */
export function noteDraft(key: string): NoteDraft {
  let draft = drafts.get(key)
  if (!draft) drafts.set(key, draft = reactive<NoteDraft>({ text: '', place: null, quote: null }))
  return draft
}
