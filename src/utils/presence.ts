// Online status words. The backend hands over what this person may see of
// someone (open now, or a last seen already rounded by the sender); these
// helpers turn it into the dot's colour and its short label.

/** Who sees my dot. */
export type Audience = 'everyone' | 'shared' | 'nobody'
/** How precisely others see my last seen. */
export type LastSeenFormat = 'roughly' | 'recently' | 'exact'
/** Who sees a child's dot, as their guardian set it. */
export type ChildAudience = 'shared' | 'guardian' | 'nobody'
/** How a child's last seen shows, as their guardian set it. */
export type ChildLastSeen = 'hidden' | LastSeenFormat
export interface ChildRules { audience: ChildAudience, last_seen: ChildLastSeen }

/** Where dots can show; each person picks which of these show them. */
export type PresencePlace = 'members' | 'chat' | 'tutoring' | 'team' | 'guardian' | 'discussions' | 'bylines' | 'search'
export const PRESENCE_PLACES: readonly PresencePlace[] = ['members', 'chat', 'tutoring', 'team', 'guardian', 'discussions', 'bylines', 'search']
export const DEFAULT_PLACES: readonly PresencePlace[] = ['members', 'chat', 'tutoring', 'team', 'guardian']

/** What `presence_list` returns for one person. */
export interface PresenceView {
  did: string
  state: 'open' | 'away'
  seen_kind: LastSeenFormat | null
  seen_at: number | null
}

/** Green is open now, amber left within the hour, grey earlier. */
export type DotKind = 'open' | 'recent' | 'earlier'
export interface Presence { kind: DotKind, label: string }

type Translate = (key: string, values?: Record<string, unknown>) => string

const MINUTE = 60
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR

function sameDay(a: Date, b: Date): boolean {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate()
}

/**
 * The dot for someone last seen at `at` (unix seconds, already rounded by
 * them) in `format`, at `now`. Null once the format shows nothing.
 */
export function lastSeenDot(at: number, format: LastSeenFormat, now: number, t: Translate, locale: string): Presence | null {
  const ago = Math.max(0, now - at)
  if (format === 'recently') return ago < DAY ? { kind: 'recent', label: t('settings.presence.seen.recently') } : null
  const kind: DotKind = ago < HOUR ? 'recent' : 'earlier'
  const when = new Date(at * 1000)
  const today = new Date(now * 1000)
  if (format === 'exact') {
    if (ago >= 30 * DAY) return null
    if (ago >= 7 * DAY) {
      const date = new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short' }).format(when)
      return { kind, label: t('settings.presence.seen.on', { when: date }) }
    }
    const time = new Intl.DateTimeFormat(locale, { hour: 'numeric', minute: '2-digit' }).format(when)
    if (sameDay(when, today)) return { kind, label: t('settings.presence.seen.at', { time }) }
    const weekday = new Intl.DateTimeFormat(locale, { weekday: 'short' }).format(when)
    return { kind, label: t('settings.presence.seen.dayAt', { day: weekday, time }) }
  }
  if (ago >= 7 * DAY) return null
  if (ago < HOUR) return { kind, label: t('settings.presence.seen.minutes', { n: Math.max(5, Math.floor(ago / MINUTE / 5) * 5) }) }
  return { kind, label: t(sameDay(when, today) ? 'settings.presence.seen.today' : 'settings.presence.seen.thisWeek') }
}

/** The dot for what the backend reported about someone. */
export function presenceDot(view: PresenceView, now: number, t: Translate, locale: string): Presence | null {
  if (view.state === 'open') return { kind: 'open', label: t('settings.presence.openNow') }
  if (view.seen_kind == null || view.seen_at == null) return null
  return lastSeenDot(view.seen_at, view.seen_kind, now, t, locale)
}

/** The places a stored `presence.show_in` value turns on; anything unknown is dropped. */
export function placesFrom(value: unknown): Set<PresencePlace> {
  if (!Array.isArray(value)) return new Set(DEFAULT_PLACES)
  return new Set(value.filter((p): p is PresencePlace => PRESENCE_PLACES.includes(p as PresencePlace)))
}
