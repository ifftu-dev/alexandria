/**
 * The candidate's side of hiring, as plain rules over the backend's records:
 * which accepted interviews are still ahead, when one can be joined, and what
 * an answer said, in words.
 */
import type { HiringRecord } from '@/types'

/** The candidate's Interviews page. Not the interviewer's `/interviews` list. */
export const CANDIDATE_INTERVIEWS_PATH = '/my-interviews'

/** An interview held in Alexandria can be joined from this long before it starts. */
export const JOIN_EARLY_MS = 15 * 60 * 1000
/** …and is still listed as upcoming for this long after its start time. */
export const JOIN_LATE_MS = 3 * 60 * 60 * 1000

/** The only decline reason the signed response knows. */
export type DeclineReason = 'no_time_works'

/** What the candidate sends back for an invitation. */
export interface InvitationAnswer {
  decision: 'accept' | 'decline'
  chosenSlot: number | null
  note: string | null
  declineReason: DeclineReason | null
}

interface StoredResponse {
  decline_reason?: unknown
  invite?: { mode?: unknown }
}

function storedResponse(record: HiringRecord): StoredResponse | null {
  try {
    const parsed: unknown = JSON.parse(record.payload_json)
    if (parsed && typeof parsed === 'object' && 'response' in parsed) {
      const response = (parsed as { response: unknown }).response
      if (response && typeof response === 'object') return response as StoredResponse
    }
  } catch {
    /* an unreadable payload says nothing more than the record's own fields */
  }
  return null
}

/** The interview takes place inside Alexandria, so the app can open its room. */
export function heldInAlexandria(record: HiringRecord): boolean {
  return storedResponse(record)?.invite?.mode === 'alexandria'
}

/** The reason the candidate gave with a decline, if they gave one. */
export function declineReasonOf(record: HiringRecord): DeclineReason | null {
  return storedResponse(record)?.decline_reason === 'no_time_works' ? 'no_time_works' : null
}

/** Accepted interviews whose time is still ahead (or under way), soonest first. */
export function upcomingInterviews(history: readonly HiringRecord[], now: number): HiringRecord[] {
  return history
    .filter((r) => r.kind === 'interview' && r.decision === 'accept' && r.chosen_slot !== null)
    .filter((r) => r.chosen_slot! * 1000 + JOIN_LATE_MS > now)
    .sort((a, b) => a.chosen_slot! - b.chosen_slot!)
}

/** Can the room of this accepted interview be entered now? */
export function canJoin(record: HiringRecord, now: number): boolean {
  return record.chosen_slot !== null && heldInAlexandria(record) && now >= record.chosen_slot * 1000 - JOIN_EARLY_MS
}

/** How long until an interview opens, in the largest whole unit that fits. */
export type Countdown =
  | { unit: 'open' }
  | { unit: 'minutes' | 'hours' | 'days'; count: number }

export function countdown(record: HiringRecord, now: number): Countdown {
  const opens = record.chosen_slot! * 1000 - (heldInAlexandria(record) ? JOIN_EARLY_MS : 0)
  const left = opens - now
  if (left <= 0) return { unit: 'open' }
  const minutes = Math.ceil(left / 60_000)
  if (minutes < 60) return { unit: 'minutes', count: minutes }
  const hours = Math.round(minutes / 60)
  if (hours < 24) return { unit: 'hours', count: hours }
  return { unit: 'days', count: Math.round(hours / 24) }
}

/** An answer in words: the catalog key under `interviews.candidate.answered` and its time, if any. */
export type AnswerWords =
  | { key: 'accepted'; slot: number }
  | { key: 'acceptedPlain' | 'otherTimes' | 'declined' | 'offerAccepted' | 'offerDeclined' }

export function answerWords(record: HiringRecord): AnswerWords {
  if (record.kind === 'offer') return { key: record.decision === 'accept' ? 'offerAccepted' : 'offerDeclined' }
  if (record.decision === 'accept' && record.chosen_slot !== null) return { key: 'accepted', slot: record.chosen_slot }
  if (record.decision === 'accept') return { key: 'acceptedPlain' }
  return { key: declineReasonOf(record) ? 'otherTimes' : 'declined' }
}

/** A proposed or chosen time, as a person reads it: "Tuesday 9 Dec, 14:00". */
export function slotWords(unix: number, locale: string): string {
  return new Intl.DateTimeFormat(locale, {
    weekday: 'long', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit',
  }).format(new Date(unix * 1000))
}
