// Display helpers for opportunities: dates, effort, measured facts and gap
// counts. Pure, so the wording rules are testable without a page.

import type { EmployerFacts, GapState, GroupProgress, Opportunity } from '@/types'

/** A day and month in `locale` ("15 Jan"); unparsable text comes back as is. */
export function shortDate(iso: string | null | undefined, locale: string): string {
  if (!iso) return ''
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return iso
  return new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short' }).format(parsed)
}

/** Effort in whole hours from 90 minutes, else in minutes. */
export function effortParts(minutes: number): { unit: 'hours' | 'minutes'; count: number } {
  return minutes >= 90 ? { unit: 'hours', count: Math.round(minutes / 60) } : { unit: 'minutes', count: minutes }
}

/** A median reply time in hours as days from two days, else as hours. */
export function replyParts(hours: number): { unit: 'days' | 'hours'; count: number } {
  return hours >= 48 ? { unit: 'days', count: Math.round(hours / 24) } : { unit: 'hours', count: Math.max(1, Math.round(hours)) }
}

/**
 * Which measured facts can be shown. Cloud withholds the median below its
 * minimum sample; a count over nothing is not a figure either. Neither ever
 * reads as zero.
 */
export function factsShown(facts: EmployerFacts | null): { response: boolean; feedback: boolean; noShows: boolean } {
  return {
    response: facts?.response_hours_median != null,
    feedback: !!facts && facts.feedback_due > 0,
    noShows: !!facts && facts.interviews_held > 0,
  }
}

/** How many gap rows are in each state, across every group. */
export function gapCounts(groups: readonly GroupProgress[]): Record<GapState, number> {
  const counts: Record<GapState, number> = { met: 0, below: 0, missing: 0, unknown_skill: 0 }
  for (const row of groups.flatMap((group) => group.rows)) counts[row.state] += 1
  return counts
}

/** Every group's minimum met. */
export function allGroupsMet(groups: readonly GroupProgress[]): boolean {
  return groups.length > 0 && groups.every((group) => group.met >= group.minimum)
}

/** The opening is past its closing time or Cloud no longer serves it. */
export function isClosed(item: Pick<Opportunity, 'closed_at'>): boolean {
  return item.closed_at !== null
}

/** The openings page for an organisation whose Cloud id this device knows. */
export function orgOpeningsPath(org: { org_id: string; cloud_origin?: string | null; name?: string | null }): string {
  const query = new URLSearchParams()
  if (org.cloud_origin) query.set('cloud', org.cloud_origin)
  if (org.name) query.set('name', org.name)
  const rest = query.toString()
  return `/settings/organisations/${encodeURIComponent(org.org_id)}/openings${rest ? `?${rest}` : ''}`
}
