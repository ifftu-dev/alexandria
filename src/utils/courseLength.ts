// How a course or tutorial length reads on a card. Courses read in hours and
// minutes ("9h 45m"), tutorials as a clock ("8:12"), like a video's length.
// The lengths come from `list_course_timings`; see `domain/course_timing.rs`
// for how lengths without data are estimated.

import type { MessageKey } from '@/i18n/keys'
import type { CourseTiming } from '@/types'

export type LengthKind = 'course' | 'tutorial'

type Translate = (key: MessageKey, values: Record<string, unknown>) => string

const pad = (n: number) => String(n).padStart(2, '0')

/** "8:12", or "1:04:09" past an hour. */
export function formatClock(seconds: number): string {
  const total = Math.max(0, Math.round(seconds))
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${m}:${pad(s)}`
}

/** "9h 45m", "3h", "45m". Rounds to the nearest minute, at least one. */
export function formatHoursMinutes(seconds: number, t: Translate): string {
  const minutesTotal = Math.max(1, Math.round(seconds / 60))
  const hours = Math.floor(minutesTotal / 60)
  const minutes = minutesTotal % 60
  if (hours === 0) return t('courses.length.minutes', { minutes })
  if (minutes === 0) return t('courses.length.hours', { hours })
  return t('courses.length.hoursMinutes', { hours, minutes })
}

/** A length in the form the kind reads in. */
export function formatLength(seconds: number, kind: LengthKind, t: Translate): string {
  return kind === 'tutorial' ? formatClock(seconds) : formatHoursMinutes(seconds, t)
}

/** One lesson's length for "next: …": "14 min". */
export function formatLessonLength(seconds: number, t: Translate): string {
  return t('courses.length.lessonMinutes', { minutes: Math.max(1, Math.round(seconds / 60)) })
}

export function lengthKind(kind: string | null | undefined): LengthKind {
  return kind === 'tutorial' ? 'tutorial' : 'course'
}

/** The enrolment's progress when it should show: enrolled and started. */
export function startedProgress(timing: CourseTiming | null | undefined) {
  const progress = timing?.progress
  return progress?.started && progress.percent !== null ? progress : null
}
