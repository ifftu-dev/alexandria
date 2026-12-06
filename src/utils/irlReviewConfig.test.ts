import { expect, it } from 'vitest'
import { createDefaultIrlReviewConfig, validateIrlReviewConfig } from './irlReviewConfig'

it.each([
  ['2028-02-29T16:30:00Z', true],
  ['2026-12-01T21:30:59.123456789+05:30', true],
  ['2026-02-29T12:30:00Z', false],
  ['2026-12-01', false],
  ['2026-12-01T12:00:00', false],
  ['2026-12-01T24:00:00Z', false],
] as const)('validates author deadlines against RFC3339 (%s)', (date, valid) => {
  const errors = validateIrlReviewConfig({ ...createDefaultIrlReviewConfig(), due_at: date, cutoff_at: date })
  expect(errors.includes('instructor.editors.irlReview.validation.invalidDueDate')).toBe(!valid)
  expect(errors.includes('instructor.editors.irlReview.validation.invalidCutoffDate')).toBe(!valid)
})
