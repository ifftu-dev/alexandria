import { beforeEach, expect, it } from 'vitest'
import {
  CHOICE_TTL_MS, clearTranscriptChoice, clearTranscriptChoices, clearTranscriptChoicesForApplication,
  pruneTranscriptChoices, savedTranscriptChoice, saveTranscriptChoice,
} from './transcriptChoice'

const NOW = Date.parse('2026-12-20T10:00:00Z')
const stored = () => Object.keys(localStorage).filter((k) => k.startsWith('interview.transcribe.')).sort()

beforeEach(() => localStorage.clear())

it('keeps a choice until the interview is over, then forgets it', () => {
  saveTranscriptChoice('iv-1', true, { application: 'app-1', until: NOW + 3_600_000 }, NOW)
  expect(savedTranscriptChoice('iv-1', NOW)).toBe(true)
  expect(savedTranscriptChoice('iv-1', NOW + 3_600_001)).toBe(false)
  expect(stored()).toEqual([])
})

it('lasts a week when the interview end is not known', () => {
  saveTranscriptChoice('iv-1', true, {}, NOW)
  expect(savedTranscriptChoice('iv-1', NOW + CHOICE_TTL_MS - 1)).toBe(true)
  pruneTranscriptChoices(NOW + CHOICE_TTL_MS)
  expect(stored()).toEqual([])
})

it('is cleared when the interview ends, or its application is over', () => {
  saveTranscriptChoice('iv-1', true, { application: 'app-1' }, NOW)
  saveTranscriptChoice('iv-2', true, { application: 'app-2' }, NOW)
  saveTranscriptChoice('iv-3', false, { application: 'app-1' }, NOW)
  clearTranscriptChoicesForApplication('app-1')
  expect(stored()).toEqual(['interview.transcribe.iv-2'])
  clearTranscriptChoice('iv-2')
  expect(stored()).toEqual([])
})

it('never outlives the profile, and ignores what it cannot read', () => {
  localStorage.setItem('interview.transcribe.old', '1')
  localStorage.setItem('other.key', 'kept')
  expect(savedTranscriptChoice('old', NOW)).toBe(false)
  saveTranscriptChoice('iv-1', true, {}, NOW)
  clearTranscriptChoices()
  expect(stored()).toEqual([])
  expect(localStorage.getItem('other.key')).toBe('kept')
})
