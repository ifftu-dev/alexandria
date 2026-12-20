import { describe, expect, it } from 'vitest'
import { allGroupsMet, effortParts, factsShown, gapCounts, replyParts } from './opportunity'
import type { EmployerFacts, GroupProgress } from '@/types'

const facts = (patch: Partial<EmployerFacts>): EmployerFacts => ({
  org_id: 'o', window_days: 365, minimum_sample: 5, response_hours_median: 30, responded: 9,
  feedback_due: 20, feedback_on_time: 18, feedback_late: 1, feedback_overdue: 1,
  interviews_held: 24, employer_no_shows: 0, fetched_at: '', ...patch,
})

describe('opportunity display rules', () => {
  it('never shows a withheld or empty fact as zero', () => {
    expect(factsShown(null)).toEqual({ response: false, feedback: false, noShows: false })
    expect(factsShown(facts({ response_hours_median: null, feedback_due: 0, interviews_held: 0 })))
      .toEqual({ response: false, feedback: false, noShows: false })
    expect(factsShown(facts({}))).toEqual({ response: true, feedback: true, noShows: true })
  })

  it('reads effort and reply time in sensible units', () => {
    expect(effortParts(180)).toEqual({ unit: 'hours', count: 3 })
    expect(effortParts(45)).toEqual({ unit: 'minutes', count: 45 })
    expect(replyParts(50)).toEqual({ unit: 'days', count: 2 })
    expect(replyParts(0.2)).toEqual({ unit: 'hours', count: 1 })
  })

  it('counts gap rows and judges groups against their own minimum', () => {
    const row = (state: GroupProgress['rows'][number]['state']) => ({ skill_id: state, skill_name: null, min_bloom: 2, held_bloom: null, state, credentials: [] })
    const groups: GroupProgress[] = [
      { mode: 'all', priority: 'essential', minimum: 1, total: 1, met: 1, rows: [row('met')] },
      { mode: 'at_least', priority: 'preferred', minimum: 2, total: 4, met: 1, rows: [row('met'), row('below'), row('missing'), row('unknown_skill')] },
    ]
    expect(gapCounts(groups)).toEqual({ met: 2, below: 1, missing: 1, unknown_skill: 1 })
    expect(allGroupsMet(groups)).toBe(false)
    expect(allGroupsMet([groups[0]!])).toBe(true)
  })
})
