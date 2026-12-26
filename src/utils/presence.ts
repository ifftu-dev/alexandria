// Online status words. The backend hands over what this person may see of
// someone (open now, or the last-seen bucket the sender's format shows);
// these helpers turn it into the dot's colour and its short label.

/** Who sees my dot. */
export type Audience = 'everyone' | 'shared' | 'nobody'
/** How precisely others see my last seen. */
export type LastSeenFormat = 'roughly' | 'recently' | 'exact'
/** Who sees a child's dot, as their guardian set it. */
export type ChildAudience = 'shared' | 'guardian' | 'nobody'
/** How a child's last seen shows, as their guardian set it. */
export type ChildLastSeen = 'hidden' | LastSeenFormat
export interface ChildRules { audience: ChildAudience, last_seen: ChildLastSeen }
/** What holds for a child until a guardian picks: `ChildRules::default` in the backend. */
export const RECOMMENDED_CHILD_RULES: Readonly<ChildRules> = { audience: 'guardian', last_seen: 'hidden' }

/** Where dots can show; each person picks which of these show them. */
export type PresencePlace = 'members' | 'chat' | 'tutoring' | 'team' | 'guardian' | 'discussions' | 'bylines' | 'search'
export const PRESENCE_PLACES: readonly PresencePlace[] = ['members', 'chat', 'tutoring', 'team', 'guardian', 'discussions', 'bylines', 'search']
export const DEFAULT_PLACES: readonly PresencePlace[] = ['members', 'chat', 'tutoring', 'team', 'guardian']

/**
 * A last seen as the backend hands it over: the bucket its owner's format
 * shows now, already aged on the backend. Nothing finer ever arrives.
 */
export type Seen =
  | { kind: 'minutes', minutes: number }
  | { kind: 'today' }
  | { kind: 'this_week' }
  | { kind: 'recently' }
  | { kind: 'exact', at: number }

/** What `presence_list` returns for one person. */
export interface PresenceView {
  did: string
  state: 'open' | 'away'
  seen: Seen | null
}

/** Green is open now, amber left within the hour, grey earlier. */
export type DotKind = 'open' | 'recent' | 'earlier'
export interface Presence { kind: DotKind, label: string }

type Translate = (key: string, values?: Record<string, unknown>) => string

const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR
const STEP = 5 * MINUTE

function sameDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate()
}

/** The Monday that starts `date`'s week. */
function monday(date: Date): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() - ((date.getDay() + 6) % 7))
}

/**
 * What `format` shows of someone who left at `at` (unix seconds), at `now`,
 * by the same rules a sender's device uses (days and weeks in this device's
 * calendar, weeks starting on Monday). For samples and fixtures; real people
 * arrive as a `Seen` already.
 */
export function seenFor(at: number, format: LastSeenFormat, now: number): Seen | null {
  if (format === 'recently') return now - at < DAY ? { kind: 'recently' } : null
  if (format === 'exact') {
    const minute = at - (at % MINUTE)
    return now - minute < 30 * DAY ? { kind: 'exact', at: minute } : null
  }
  const step = at - (at % STEP)
  const age = now - step
  if (age < HOUR) return { kind: 'minutes', minutes: Math.max(5, Math.floor(age / STEP) * 5) }
  const when = new Date(step * 1000)
  const today = new Date(now * 1000)
  if (sameDay(when, today)) return { kind: 'today' }
  if (sameDay(monday(when), monday(today))) return { kind: 'this_week' }
  return null
}

/** The time, then the weekday and time, then the date, for an exact last seen. */
function exactDot(at: number, now: number, t: Translate, locale: string): Presence | null {
  const ago = Math.max(0, now - at)
  if (ago >= 30 * DAY) return null
  const kind: DotKind = ago < HOUR ? 'recent' : 'earlier'
  const when = new Date(at * 1000)
  if (ago >= 7 * DAY) {
    const date = new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short' }).format(when)
    return { kind, label: t('settings.presence.seen.on', { when: date }) }
  }
  const time = new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit' }).format(when)
  if (sameDay(when, new Date(now * 1000))) return { kind, label: t('settings.presence.seen.at', { time }) }
  const weekday = new Intl.DateTimeFormat(locale, { weekday: 'short' }).format(when)
  return { kind, label: t('settings.presence.seen.dayAt', { day: weekday, time }) }
}

/** The dot for a last seen, in the viewer's language. */
export function seenDot(seen: Seen, now: number, t: Translate, locale: string): Presence | null {
  switch (seen.kind) {
    case 'minutes': return { kind: 'recent', label: t('settings.presence.seen.minutes', { n: seen.minutes }) }
    case 'recently': return { kind: 'recent', label: t('settings.presence.seen.recently') }
    case 'today': return { kind: 'earlier', label: t('settings.presence.seen.today') }
    case 'this_week': return { kind: 'earlier', label: t('settings.presence.seen.thisWeek') }
    case 'exact': return exactDot(seen.at, now, t, locale)
  }
}

/** The dot for someone who left at `at` in `format`, at `now`. Null once the format shows nothing. */
export function lastSeenDot(at: number, format: LastSeenFormat, now: number, t: Translate, locale: string): Presence | null {
  const seen = seenFor(at, format, now)
  return seen ? seenDot(seen, now, t, locale) : null
}

/** The dot for what the backend reported about someone. */
export function presenceDot(view: PresenceView, now: number, t: Translate, locale: string): Presence | null {
  if (view.state === 'open') return { kind: 'open', label: t('settings.presence.openNow') }
  return view.seen ? seenDot(view.seen, now, t, locale) : null
}

/** The places a stored `presence.show_in` value turns on; anything unknown is dropped. */
export function placesFrom(value: unknown): Set<PresencePlace> {
  if (!Array.isArray(value)) return new Set(DEFAULT_PLACES)
  return new Set(value.filter((p): p is PresencePlace => PRESENCE_PLACES.includes(p as PresencePlace)))
}
