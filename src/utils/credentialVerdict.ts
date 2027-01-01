// How the employer's checks see a shared credential, in the learner's words.
const VERDICT = {
  accepted: { key: 'credentials.share.verdict.valid', symbol: '✓', tone: 'verdict-valid' },
  pending: { key: 'credentials.share.verdict.cantConfirm', symbol: '?', tone: 'verdict-pending' },
  rejected: { key: 'credentials.share.verdict.notValid', symbol: '✕', tone: 'verdict-not-valid' },
} as const

export type CredentialVerdict = (typeof VERDICT)[keyof typeof VERDICT]

/** The verdict for a decision; anything unknown reads as not valid. */
export function verdictOf(decision: string | null | undefined): CredentialVerdict {
  return decision === 'accepted' || decision === 'pending' ? VERDICT[decision] : VERDICT.rejected
}
