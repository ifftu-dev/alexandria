/**
 * Who a card credits: a lead person (instructor, host, author) and any
 * co-people, named compactly. Names come from the snapshot that travelled
 * with the content, unless a fresher name for the same DID is known locally.
 * A DID or a stake address is never a name: with nothing better, a person
 * gets the neutral role label (`fallback`).
 */

export interface BylinePerson {
  did?: string | null
  display_name?: string | null
  username?: string | null
}

/** A fresher name for a DID, from this device's own profile cache. */
export interface FreshName {
  displayName: string | null
  username: string | null
}

export interface BylineLabels {
  /** Neutral name for someone with no known name ("Instructor"). */
  fallback: string
  /** "Asha and Tom" */
  pair: (first: string, second: string) => string
  /** "Asha +2" */
  more: (first: string, count: number) => string
  /** Every name joined for a tooltip or accessible label. */
  list: (names: string[]) => string
}

export interface Byline {
  /** What the card shows. */
  text: string
  /** Every name, for the tooltip and the accessible label. */
  full: string
  /** Number of people credited. */
  count: number
  /** How many of them have a name, not the neutral label. */
  named: number
}

const clean = (value: string | null | undefined): string | null => {
  const trimmed = value?.trim()
  return trimmed ? trimmed : null
}

const handle = (username: string | null): string | null =>
  username ? `@${username.replace(/^@/, '')}` : null

/** The name to show for one person, or null when nothing names them. */
export function personName(person: BylinePerson | null | undefined, fresh?: FreshName | null): string | null {
  if (!person) return null
  return clean(fresh?.displayName)
    ?? clean(person.display_name)
    ?? handle(clean(fresh?.username))
    ?? handle(clean(person.username))
}

/** The byline for a lead and their co-people, in that order. */
export function bylineFor(
  people: ReadonlyArray<BylinePerson | null | undefined>,
  labels: BylineLabels,
  fresh: (did: string) => FreshName | null = () => null,
): Byline {
  const present = people.filter((person): person is BylinePerson => !!person)
  if (present.length === 0) return { text: labels.fallback, full: labels.fallback, count: 0, named: 0 }
  const known = present.map(person => personName(person, person.did ? fresh(person.did) : null))
  const names = known.map(name => name ?? labels.fallback)
  const [first, second] = names as [string, ...string[]]
  const text = names.length === 1
    ? first
    : names.length === 2
      ? labels.pair(first, second!)
      : labels.more(first, names.length - 1)
  return { text, full: labels.list(names), count: names.length, named: known.filter(Boolean).length }
}

/** Where a person's profile lives: their DID, else their username. */
export function profilePath(person: BylinePerson | null | undefined): string | null {
  if (!person) return null
  if (person.did) return `/u/${person.did}`
  const username = clean(person.username)?.replace(/^@/, '')
  return username ? `/u/${username}` : null
}

export function teachingProfilePath(did: string): string {
  return `/u/${encodeURIComponent(did)}/teaching`
}

/** A course's owner as a byline person, from a course row or a catalog entry. */
export function courseLead(course: {
  creator_did?: string | null
  author_did?: string | null
  author_name?: string | null
  author_username?: string | null
}): BylinePerson {
  return {
    did: course.creator_did ?? course.author_did ?? null,
    display_name: course.author_name ?? null,
    username: course.author_username ?? null,
  }
}

/** The names a course credits, lead first, skipping anyone unnamed. */
export function courseTeamNames(course: Parameters<typeof courseLead>[0] & {
  co_instructors?: readonly BylinePerson[] | null
}): string[] {
  return [courseLead(course), ...(course.co_instructors ?? [])]
    .map(person => personName(person))
    .filter((name): name is string => !!name)
}
