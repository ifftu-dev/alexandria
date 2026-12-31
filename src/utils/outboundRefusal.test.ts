import { expect, it } from 'vitest'
import { failureWords } from './outboundRefusal'

const t = (key: string) => `[${key}]`

it('puts a refusal in the learner\'s language and keeps any other message', () => {
  expect(failureWords("openings_not_available: openings aren't available on this profile yet", t)).toBe('[opportunities.unavailable]')
  expect(failureWords(new Error('guardian_approval_needed: approval'), t)).toBe('[organisations.refused.guardianNeeded]')
  expect(failureWords('listing: listing_adults_only: for adults', t)).toBe('[organisations.refused.listingAdultsOnly]')
  expect(failureWords('network error: timed out', t)).toBe('network error: timed out')
})
