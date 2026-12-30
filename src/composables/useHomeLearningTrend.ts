import { shallowRef, watch, type Ref } from 'vue'
import type { Chapter, Element, ElementProgress, Enrollment } from '@/types'
import {
  completionTimestamp,
  estimateElementMinutes,
  INSIGHTS_FETCH_CONCURRENCY,
  mapWithConcurrency,
  type CompletedLessonEntry,
} from './useLearningInsights'
import { getProfileSessionToken } from './profileSession'
import { useLocalApi } from './useLocalApi'
import { useProfiles } from './useProfiles'

function addDays(date: Date, days: number): Date {
  return new Date(date.getFullYear(), date.getMonth(), date.getDate() + days)
}

export function completeWeekDates(now: Date): Date[] {
  const monday = addDays(now, -((now.getDay() + 6) % 7))
  return Array.from({ length: 15 }, (_, index) => addDays(monday, index - 14))
}

export function summarizeHomeLearning(
  dates: readonly Date[],
  completedEntries: readonly CompletedLessonEntry[],
  historyStart: number,
) {
  const days = dates.slice(0, -1).map((date, index) => {
    const end = dates[index + 1]!.getTime()
    const minutes = completedEntries
      .filter(entry => entry.timestampMs >= date.getTime() && entry.timestampMs < end)
      .reduce((sum, entry) => sum + entry.minutes, 0)
    return { date, minutes: end <= historyStart ? null : minutes }
  })
  const previous = days.slice(0, 7)
  const recent = days.slice(7)
  const total = (week: typeof days) => week.reduce((sum, day) => sum + (day.minutes ?? 0), 0)
  return { previous, recent, previousMinutes: total(previous), recentMinutes: total(recent) }
}

export function homeLearningHeadline(trend: ReturnType<typeof useHomeLearningTrend>['value'], locale: string) {
  const hours = (minutes: number, signed = false) => new Intl.NumberFormat(locale, {
    style: 'unit',
    unit: 'hour',
    unitDisplay: 'short',
    maximumFractionDigits: 2,
    signDisplay: signed ? 'exceptZero' : 'auto',
  }).format(minutes / 60)
  const available = trend && !trend.unavailable && trend.recent.some(day => day.minutes !== null)
  return {
    total: available ? hours(trend.recentMinutes) : '—',
    partial: !!available && (trend.partial || trend.historyStart > trend.recent[0]!.date.getTime()),
    delta: available && !trend.partial && trend.historyStart <= trend.previous[0]!.date.getTime()
      ? hours(trend.recentMinutes - trend.previousMinutes, true)
      : null,
  }
}

export type HomeLearningTrend = ReturnType<typeof summarizeHomeLearning> & {
  partial: boolean
  unavailable: boolean
  historyStart: number
}

/** `trend` can be kept by the caller: it shows until a newer one is worked out for the same profile. */
export function useHomeLearningTrend(
  enrollments: Readonly<Ref<readonly Enrollment[]>>,
  enabled: Readonly<Ref<boolean>>,
  trend: Ref<HomeLearningTrend | null> = shallowRef(null),
) {
  const { invoke } = useLocalApi()
  const { activeProfile, activeProfileId } = useProfiles()

  let oldProfileEnrollments: readonly Enrollment[] | undefined
  watch([enabled, enrollments, activeProfileId], async ([show, enrolled, profileId], previous, onCleanup) => {
    if (!show || (previous.length && previous[2] !== profileId)) trend.value = null
    // When a profile changes, wait for Home's enrolment list for the new session.
    if (previous?.[2] !== profileId) oldProfileEnrollments = previous?.[1]
    if (!show || !profileId || enrolled === oldProfileEnrollments) return
    const session = getProfileSessionToken()
    let cancelled = false
    onCleanup(() => { cancelled = true })
    const stale = () => cancelled || session !== getProfileSessionToken() || profileId !== activeProfileId.value
    const dates = completeWeekDates(new Date())
    const start = dates[0]!.getTime()
    const end = dates[14]!.getTime()
    let historyStart = Date.parse(activeProfile?.value?.created_at ?? '')
    if (!Number.isFinite(historyStart)) historyStart = Infinity
    let partial = false
    let progressReads = 0

    const progress = await mapWithConcurrency(enrolled, INSIGHTS_FETCH_CONCURRENCY, async enrollment => {
      try {
        const rows = await invoke<ElementProgress[]>('get_progress', { enrollmentId: enrollment.id })
        if (!Array.isArray(rows)) throw new Error('Missing lesson progress')
        progressReads++
        return { enrollment, rows }
      } catch {
        partial = true
        return { enrollment, rows: [] }
      }
    }, stale)
    if (stale()) return

    const firstCompletion = new Map<string, { timestampMs: number; courseId: string }>()
    for (const { enrollment, rows } of progress) {
      const enrolledAt = Date.parse(enrollment.enrolled_at)
      if (Number.isFinite(enrolledAt)) historyStart = Math.min(historyStart, enrolledAt)
      for (const row of rows) {
        if (row.status !== 'completed') continue
        const timestampMs = completionTimestamp(row)
        if (!Number.isFinite(timestampMs)) {
          partial = true
          continue
        }
        historyStart = Math.min(historyStart, timestampMs)
        const existing = firstCompletion.get(row.element_id)
        // Re-enrolling can give the same lesson another completion row.
        if (!existing || timestampMs < existing.timestampMs) {
          firstCompletion.set(row.element_id, { timestampMs, courseId: enrollment.course_id })
        }
      }
    }

    const inRange = [...firstCompletion.entries()].filter(([, entry]) => entry.timestampMs >= start && entry.timestampMs < end)
    const courseIds = [...new Set(inRange.map(([, entry]) => entry.courseId))]
    const chapters = await mapWithConcurrency(courseIds, INSIGHTS_FETCH_CONCURRENCY, async courseId =>
      (await invoke<Chapter[]>('list_chapters', { courseId }).catch(() => [])) ?? [], stale)
    if (stale()) return
    const elementGroups = await mapWithConcurrency(chapters.flat(), INSIGHTS_FETCH_CONCURRENCY, async chapter =>
      (await invoke<Element[]>('list_elements', { chapterId: chapter.id }).catch(() => [])) ?? [], stale)
    if (stale()) return

    const elements = new Map(elementGroups.flat().map(element => [element.id, element]))
    const completedEntries: CompletedLessonEntry[] = []
    for (const [elementId, { timestampMs }] of inRange) {
      const element = elements.get(elementId)
      if (element) completedEntries.push({ timestampMs, minutes: estimateElementMinutes(element) })
      else partial = true
    }
    trend.value = {
      ...summarizeHomeLearning(dates, completedEntries, historyStart),
      historyStart,
      partial,
      unavailable: (enrolled.length > 0 && progressReads === 0) || (inRange.length > 0 && completedEntries.length === 0),
    }
  }, { immediate: true })

  return trend
}
