// The candidate's "Transcribe what I say" choice for one interview, kept on
// this device so the lobby shows it again and the call's transcript can
// honour it. Off unless the candidate ticked it.
//
// The choice belongs to the profile that made it and to one interview, so it
// is cleared when the interview ends, when its application is withdrawn or
// closed, when it passes its end date, and when the profile locks or
// switches. An entry this build cannot read counts as no choice.
const PREFIX = 'interview.transcribe.'
const key = (interviewId: string) => `${PREFIX}${interviewId}`

/** How long a choice is kept when the interview's own end is not known. */
export const CHOICE_TTL_MS = 7 * 24 * 60 * 60 * 1000

interface Entry {
  on: boolean
  /** Epoch milliseconds after which the choice is dropped. */
  until: number
  /** The application whose round holds the interview, when known. */
  application: string | null
}

function read(raw: string | null): Entry | null {
  if (raw === null) return null
  try {
    const value: unknown = JSON.parse(raw)
    if (typeof value !== 'object' || value === null) return null
    const entry = value as Record<string, unknown>
    if (typeof entry.on !== 'boolean' || typeof entry.until !== 'number') return null
    return { on: entry.on, until: entry.until, application: typeof entry.application === 'string' ? entry.application : null }
  } catch {
    return null
  }
}

/** Every stored choice key. */
function keys(): string[] {
  const found: string[] = []
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const name = localStorage.key(i)
      if (name?.startsWith(PREFIX)) found.push(name)
    }
  } catch { /* Storage may be disabled. */ }
  return found
}

function remove(names: string[]): void {
  for (const name of names) {
    try { localStorage.removeItem(name) } catch { /* Storage may be disabled. */ }
  }
}

/** Drop choices past their end date, and any this build cannot read. */
export function pruneTranscriptChoices(now = Date.now()): void {
  remove(keys().filter((name) => {
    let entry: Entry | null = null
    try { entry = read(localStorage.getItem(name)) } catch { /* Unreadable counts as gone. */ }
    return !entry || entry.until <= now
  }))
}

export function savedTranscriptChoice(interviewId: string, now = Date.now()): boolean {
  pruneTranscriptChoices(now)
  try { return read(localStorage.getItem(key(interviewId)))?.on === true } catch { return false }
}

/**
 * Keep the choice. `until` is when the interview is over (its booked end,
 * say); without it the choice lasts {@link CHOICE_TTL_MS}.
 */
export function saveTranscriptChoice(
  interviewId: string,
  transcribe: boolean,
  scope: { application?: string | null; until?: number | null } = {},
  now = Date.now(),
): void {
  const entry: Entry = {
    on: transcribe,
    until: scope.until && scope.until > now ? scope.until : now + CHOICE_TTL_MS,
    application: scope.application ?? null,
  }
  try { localStorage.setItem(key(interviewId), JSON.stringify(entry)) } catch { /* The choice still holds for this visit. */ }
}

/** The interview ended. */
export function clearTranscriptChoice(interviewId: string): void {
  remove([key(interviewId)])
}

/** The application was withdrawn or closed: its interviews' choices go. */
export function clearTranscriptChoicesForApplication(applicationId: string): void {
  remove(keys().filter((name) => {
    try { return read(localStorage.getItem(name))?.application === applicationId } catch { return false }
  }))
}

/** The profile locked or switched: no choice outlives it. */
export function clearTranscriptChoices(): void {
  remove(keys())
}
