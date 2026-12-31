// Commands that send something about the learner to another party reject with
// `<code>: <message>` when this profile may not, sometimes behind the name of
// the step that failed. These are the words for each.
import { errorMessage } from './errorMessage'

const WORDS = {
  awaiting_guardian: 'organisations.refused.awaitingGuardian',
  openings_not_available: 'opportunities.unavailable',
  listing_adults_only: 'organisations.refused.listingAdultsOnly',
  guardian_approval_needed: 'organisations.refused.guardianNeeded',
  profile_unreadable: 'organisations.refused.unreadable',
} as const

type Key = (typeof WORDS)[keyof typeof WORDS]

/** A failure in the learner's language when it is such a refusal, else its own message. */
export function failureWords(cause: unknown, t: (key: Key) => string): string {
  const message = errorMessage(cause)
  for (const [, code = ''] of message.matchAll(/\b([a-z_]+): /g)) {
    if (code in WORDS) return t(WORDS[code as keyof typeof WORDS])
  }
  return message
}
