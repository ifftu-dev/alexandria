import { describe, expect, it } from 'vitest'
import type { CourseTiming } from '@/types'
import { formatClock, formatHoursMinutes, formatLength, formatLessonLength, lengthKind, startedProgress } from './courseLength'

// A stand-in for vue-i18n's `t` that shows the key and its values.
const t = (key: string, values: Record<string, unknown>) =>
  `${key.split('.').pop()}(${Object.entries(values).map(([k, v]) => `${k}=${v}`).join(',')})`

const timing = (progress: CourseTiming['progress']): CourseTiming => ({
  course_id: 'c', total_seconds: 3600, element_count: 3, estimated: true, progress,
})
const progress = (over: Partial<NonNullable<CourseTiming['progress']>> = {}): NonNullable<CourseTiming['progress']> => ({
  enrollment_id: 'e', started: true, completed: false, completed_seconds: 1512, remaining_seconds: 2088, percent: 42,
  next_element_id: null, next_element_title: null, next_element_seconds: null, ...over,
})

describe('course lengths', () => {
  it('reads tutorials as a clock', () => {
    expect(formatClock(492)).toBe('8:12')
    expect(formatClock(59)).toBe('0:59')
    expect(formatClock(3849)).toBe('1:04:09')
    expect(formatLength(305, 'tutorial', t)).toBe('5:05')
  })

  it('reads courses in hours and minutes, rounded to the minute', () => {
    expect(formatHoursMinutes(9 * 3600 + 45 * 60, t)).toBe('hoursMinutes(hours=9,minutes=45)')
    expect(formatHoursMinutes(3 * 3600 + 20, t)).toBe('hours(hours=3)')
    expect(formatHoursMinutes(45 * 60 + 29, t)).toBe('minutes(minutes=45)')
    // Never "0m": a few seconds still reads as a minute.
    expect(formatHoursMinutes(4, t)).toBe('minutes(minutes=1)')
    expect(formatLength(20400, 'course', t)).toBe('hoursMinutes(hours=5,minutes=40)')
  })

  it('reads a lesson in whole minutes', () => {
    expect(formatLessonLength(14 * 60, t)).toBe('lessonMinutes(minutes=14)')
    expect(formatLessonLength(10, t)).toBe('lessonMinutes(minutes=1)')
  })

  it('treats anything but a tutorial as a course', () => {
    expect(lengthKind('tutorial')).toBe('tutorial')
    expect(lengthKind('course')).toBe('course')
    expect(lengthKind(undefined)).toBe('course')
  })

  it('shows progress only once an enrolment has started and has a percent', () => {
    expect(startedProgress(null)).toBeNull()
    expect(startedProgress(timing(null))).toBeNull()
    expect(startedProgress(timing(progress({ started: false, percent: 0 })))).toBeNull()
    expect(startedProgress(timing(progress({ percent: null })))).toBeNull()
    expect(startedProgress(timing(progress()))?.percent).toBe(42)
  })
})
