import { describe, expect, it } from 'vitest'
import { READING_HIDE_THRESHOLD, readingChromeShown, type ReadingChromeInput } from './useReadingMode'

// A phone text lesson, bars shown, nothing focused, mid-lesson, no event yet.
const reading = (change: Partial<ReadingChromeInput> = {}): ReadingChromeInput => ({
  shown: true, lessonType: 'text', phone: true, entering: false, editing: false,
  focusInBars: false, atEnd: false, ...change,
})
const down = (distance: number) => ({ direction: 'down' as const, distance })

describe('readingChromeShown', () => {
  it('hides the bars once a downward scroll passes the threshold', () => {
    expect(readingChromeShown(reading({ scroll: down(READING_HIDE_THRESHOLD + 1) }))).toBe(false)
  })

  it('keeps the bars through a small downward scroll', () => {
    expect(readingChromeShown(reading({ scroll: down(READING_HIDE_THRESHOLD) }))).toBe(true)
  })

  it('keeps the bars hidden while reading on', () => {
    expect(readingChromeShown(reading({ shown: false, scroll: down(4) }))).toBe(false)
  })

  it.each(['video', 'quiz', 'plugin', 'package', 'assessment', 'objective_single_mcq', null])('never hides them in a %s lesson', (lessonType) => {
    expect(readingChromeShown(reading({ lessonType, scroll: down(400) }))).toBe(true)
  })

  it('never hides them wider than a phone', () => {
    expect(readingChromeShown(reading({ phone: false, scroll: down(400) }))).toBe(true)
  })

  it('brings them back on any scroll up', () => {
    expect(readingChromeShown(reading({ shown: false, scroll: { direction: 'up', distance: 1 } }))).toBe(true)
  })

  it('brings them back on a tap in the reading area', () => {
    expect(readingChromeShown(reading({ shown: false, tapped: true }))).toBe(true)
  })

  it('brings them back at the end of the lesson', () => {
    expect(readingChromeShown(reading({ shown: false, atEnd: true, scroll: down(400) }))).toBe(true)
  })

  it('brings them back when focus moves into them', () => {
    expect(readingChromeShown(reading({ shown: false, focusInBars: true, scroll: down(400) }))).toBe(true)
  })

  it('keeps them while a text field has focus or the keyboard is open', () => {
    expect(readingChromeShown(reading({ editing: true, scroll: down(400) }))).toBe(true)
  })

  it('shows them on entry to a lesson', () => {
    expect(readingChromeShown(reading({ shown: false, entering: true }))).toBe(true)
  })
})
