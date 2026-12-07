// What a host shows for each participant's interview choices. Each person
// answers on their own device (or, with no device in the call, on a hand-over
// step on the interviewer's); the host only shows what was recorded.
import type { InterviewConsentChoices, InterviewParticipant } from '@/types'

export type ConsentChoice = 'transcript' | 'integrity' | 'camera' | 'voice'
/** A choice as answered (`on`), declined, or not answered yet. */
export type ConsentChoiceState = 'on' | 'declined' | 'unanswered'

type Recorded = Pick<InterviewParticipant, 'consented_at' | 'revoked_at' | 'consent_transcription' | 'consent_sentinel' | 'consent_camera' | 'consent_voice'>

const COLUMN: Record<ConsentChoice, keyof Recorded> = {
  transcript: 'consent_transcription',
  integrity: 'consent_sentinel',
  camera: 'consent_camera',
  voice: 'consent_voice',
}

export function choiceState(person: Recorded, choice: ConsentChoice): ConsentChoiceState {
  if (!person.consented_at) return 'unanswered'
  return person[COLUMN[choice]] === true && !person.revoked_at ? 'on' : 'declined'
}

/**
 * The choices that apply to a participant. Everyone chooses the transcript.
 * On a panel seat the integrity check runs on the candidate's own device, so
 * only the candidate has its three choices; in a local interview the checks
 * run on this device when the interview turned them on.
 */
export function choicesFor(person: Pick<InterviewParticipant, 'role'>, context: { panelSeat: boolean; sentinelEnabled: boolean }): ConsentChoice[] {
  if (context.panelSeat) return person.role === 'candidate' ? ['transcript', 'integrity', 'camera', 'voice'] : ['transcript']
  return context.sentinelEnabled ? ['transcript', 'integrity', 'camera'] : ['transcript']
}

/** A participant's recorded choices in the room channel's shape. */
export function recordedChoices(person: Recorded): InterviewConsentChoices {
  const integrity = person.consent_sentinel && !person.revoked_at
  return {
    transcript: person.consent_transcription && !person.revoked_at,
    integrity,
    camera: integrity && person.consent_camera,
    voice: integrity && person.consent_voice,
  }
}
