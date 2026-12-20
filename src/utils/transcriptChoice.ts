// The candidate's "Transcribe what I say" choice for one interview, kept on
// this device so the lobby shows it again and the call's transcript can
// honour it. Off unless the candidate ticked it.
const key = (interviewId: string) => `interview.transcribe.${interviewId}`

export function savedTranscriptChoice(interviewId: string): boolean {
  try { return localStorage.getItem(key(interviewId)) === '1' } catch { return false }
}

export function saveTranscriptChoice(interviewId: string, transcribe: boolean): void {
  try { localStorage.setItem(key(interviewId), transcribe ? '1' : '0') } catch { /* The choice still holds for this visit. */ }
}
