import { flushPromises } from '@vue/test-utils'
import { effectScope, ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Enrollment } from '@/types'
import { completeWeekDates, homeLearningHeadline, summarizeHomeLearning, useHomeLearningTrend } from '../useHomeLearningTrend'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
const profileId = ref('profile-1')
const profile = ref({ created_at: '2026-01-01T00:00:00Z' })
vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('../useProfiles', () => ({ useProfiles: () => ({ activeProfileId: profileId, activeProfile: profile }) }))

const enrollment = (id: string, courseId = 'course'): Enrollment => ({
  id, course_id: courseId, enrolled_at: '2026-01-01T00:00:00Z', status: 'active',
  course_document_cid: null, course_document_version: null, completion_policy_json: null,
  completed_at: null, updated_at: '2026-03-20T00:00:00Z', last_element_id: null,
})
const completion = (day: number, element_id = 'lesson') => ({
  element_id, status: 'completed', completed_at: new Date(2026, 2, day, 12).toISOString(),
})

describe('Home learning trend', () => {
  let scope = effectScope()

  beforeEach(() => {
    scope = effectScope()
    profileId.value = 'profile-1'
    invoke.mockReset()
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(new Date(2026, 2, 25, 11))
  })

  afterEach(() => {
    scope.stop()
    vi.useRealTimers()
  })

  it('uses two complete local Monday–Sunday weeks and excludes the current week', () => {
    const dates = completeWeekDates(new Date(2026, 2, 9, 13))
    expect(dates[0]).toEqual(new Date(2026, 1, 23))
    expect(dates[7]).toEqual(new Date(2026, 2, 2))
    expect(dates[14]).toEqual(new Date(2026, 2, 9))

    const summary = summarizeHomeLearning(dates, [
      { timestampMs: dates[0]!.getTime() - 1, minutes: 99 },
      { timestampMs: dates[7]!.getTime() - 1, minutes: 3 },
      { timestampMs: dates[7]!.getTime(), minutes: 1 },
      { timestampMs: dates[14]!.getTime(), minutes: 99 },
    ], dates[5]!.getTime())
    expect(summary.previous.map(day => day.minutes)).toEqual([null, null, null, null, null, 0, 3])
    expect(summary.previousMinutes).toBe(3)
    expect(summary.recentMinutes).toBe(1)
  })

  it('counts a re-enrolled lesson once and fetches durations only for courses with relevant completions', async () => {
    invoke.mockImplementation(async (command, args) => {
      if (command === 'get_progress') {
        if (args.enrollmentId === 'first') return [completion(9)]
        if (args.enrollmentId === 'repeat') return [completion(17)]
        return [completion(23, 'this-week')]
      }
      if (command === 'list_chapters') return [{ id: 'chapter' }]
      if (command === 'list_elements') return [{ id: 'lesson', duration_seconds: 50 }]
      throw new Error(command)
    })
    const enrolled = ref([enrollment('first'), enrollment('repeat'), enrollment('current', 'other-course')])
    const enabled = ref(false)
    const trend = scope.run(() => useHomeLearningTrend(enrolled, enabled))!
    await flushPromises()
    expect(invoke).not.toHaveBeenCalled()
    enabled.value = true
    await flushPromises()
    expect(trend.value).toMatchObject({ recentMinutes: 0, previousMinutes: 1, partial: false, unavailable: false })
    expect(invoke.mock.calls.map(([command]) => command)).toEqual([
      'get_progress', 'get_progress', 'get_progress', 'list_chapters', 'list_elements',
    ])
    expect(invoke).toHaveBeenCalledWith('list_chapters', { courseId: 'course' })
  })

  it('keeps available estimates when progress is partially unavailable', async () => {
    invoke.mockImplementation(async (command, args) => {
      if (command === 'get_progress' && args.enrollmentId === 'failed') throw new Error('Unavailable')
      if (command === 'get_progress') return [completion(17)]
      if (command === 'list_chapters') return [{ id: 'chapter' }]
      if (command === 'list_elements') return [{ id: 'lesson', element_type: 'video' }]
      throw new Error(command)
    })
    const trend = scope.run(() => useHomeLearningTrend(ref([enrollment('ok'), enrollment('failed')]), ref(true)))!
    await flushPromises()
    expect(trend.value).toMatchObject({ recentMinutes: 12, partial: true, unavailable: false })
  })

  it('discards unfinished data and does not fetch old enrolments on profile switch', async () => {
    let finish!: (rows: ReturnType<typeof completion>[]) => void
    invoke.mockReturnValueOnce(new Promise(resolve => { finish = resolve }))
    const trend = scope.run(() => useHomeLearningTrend(ref([enrollment('old')]), ref(true)))!
    profileId.value = 'profile-2'
    await flushPromises()
    finish([completion(17)])
    await flushPromises()
    expect(trend.value).toBeNull()
    expect(invoke.mock.calls).toEqual([['get_progress', { enrollmentId: 'old' }]])
  })

  describe('headline', () => {
    const dates = completeWeekDates(new Date(2026, 2, 25, 11))
    const trend = (minutes: { timestampMs: number; minutes: number }[], historyStart: number, partial = false) => ({
      ...summarizeHomeLearning(dates, minutes, historyStart), historyStart, partial, unavailable: false,
    })

    it('shows a true zero and a zero change when both weeks had no learning', () => {
      expect(homeLearningHeadline(trend([], 0), 'en')).toEqual({ total: '0 hr', partial: false, delta: '0 hr' })
    })

    it('reports last week and the change against the week before', () => {
      const headline = homeLearningHeadline(trend([
        { timestampMs: dates[1]!.getTime(), minutes: 30 },
        { timestampMs: dates[8]!.getTime(), minutes: 120 },
      ], 0), 'en')
      expect(headline).toEqual({ total: '2 hr', partial: false, delta: '+1.5 hr' })
    })

    it('marks missing history as unknown instead of zero', () => {
      expect(homeLearningHeadline(trend([], Infinity), 'en')).toEqual({ total: '—', partial: false, delta: null })
      expect(homeLearningHeadline(null, 'en')).toEqual({ total: '—', partial: false, delta: null })
      expect(homeLearningHeadline({ ...trend([], 0), unavailable: true }, 'en').total).toBe('—')
    })

    it('flags partial estimates and withholds the change', () => {
      const midWeek = homeLearningHeadline(trend([], dates[10]!.getTime()), 'en')
      expect(midWeek).toEqual({ total: '0 hr', partial: true, delta: null })
      const failedReads = homeLearningHeadline(trend([], 0, true), 'en')
      expect(failedReads).toMatchObject({ partial: true, delta: null })
      const newLastFortnight = homeLearningHeadline(trend([], dates[3]!.getTime()), 'en')
      expect(newLastFortnight).toEqual({ total: '0 hr', partial: false, delta: null })
    })
  })
})
