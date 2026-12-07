// The candidate's own interview choices for the call they are in: made in
// their lobby, sent to the panel over the call's room channel once joined,
// and changed or withdrawn from the call. The panel's devices record them;
// nobody else can answer for the candidate.
import { readonly, ref } from 'vue'
import type { InterviewConsentChoices } from '@/types'
import { useInterviewSignals } from '@/composables/useInterviewSignals'

let openingId: string | undefined
const choices = ref<InterviewConsentChoices | null>(null)

export function useCandidateChoices() {
  const signals = useInterviewSignals()
  /** Keep and send the candidate's current choices. */
  async function announce(next: InterviewConsentChoices, opening?: string) {
    if (opening) openingId = opening
    choices.value = { ...next }
    await signals.sendConsent('candidate', next, openingId)
  }
  /** The call ended: nothing is announced any more. */
  function clear() {
    openingId = undefined
    choices.value = null
  }
  return { choices: readonly(choices), announce, clear }
}
