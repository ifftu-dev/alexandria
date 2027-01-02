import { chatErrorCode } from './chatErrors'

/** Whether notes are closed because an assessment is in progress. */
export function notesPaused(error: unknown): boolean {
  return chatErrorCode(error) === 'assessment_active'
}

/** The message for a note that could not be saved or read. */
export function noteErrorKey(error: unknown): 'notes.errors.assessmentItem' | 'notes.errors.paused' | 'notes.errors.generic' {
  switch (chatErrorCode(error)) {
    case 'assessment_item': return 'notes.errors.assessmentItem'
    case 'assessment_active': return 'notes.errors.paused'
    default: return 'notes.errors.generic'
  }
}
