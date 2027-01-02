// Real-data learning insights composable for Track 08 (study planner, revision
// deck, and learning analytics). Pulls enrollments, courses, chapters, elements,
// and element progress from the active profile's backend via `useLocalApi()`,
// with bounded fetch concurrency, visible error propagation, and stale-result
// guards across profile lock/switch.

import { computed, ref, watch } from 'vue'
import { useLocalApi } from './useLocalApi'
import { useProfiles } from './useProfiles'
import { getProfileSessionToken } from './profileSession'
import type { Chapter, Course, Element, ElementProgress, Enrollment, SavedRecallQuestion } from '@/types'
import type { AnalyticsWindowDays, RevisionCadence, StudyDay, StudyPace } from './learningPersonalizationRegistry'

export const INSIGHTS_FETCH_CONCURRENCY = 4

export interface CompletedLessonEntry {
  timestampMs: number
  minutes: number
}

export function completionTimestamp(row: Pick<ElementProgress, 'completed_at' | 'updated_at'>): number {
  return Date.parse(row.completed_at ?? row.updated_at ?? '')
}

export interface CourseStudySnapshot {
  enrollment: Enrollment
  course: Course
  totalElements: number
  completedElements: number
  remainingElements: number
  progressPercent: number
  remainingMinutes: number
  completedMinutes: number
  averageScore: number | null
  scoredCount: number
  nextElement: { id: string; title: string; elementType: string; estimatedMinutes: number } | null
  reviewCandidates: RevisionCourseCandidate[]
  completedEntries: CompletedLessonEntry[]
}

export interface RevisionCourseCandidate {
  key: string
  courseId: string
  courseTitle: string
  elementId: string
  lessonTitle: string
  reason: 'low_score' | 'spaced_review'
  scorePercent: number | null
  completedAt: string | null
}

export interface PlannedCourseSlice {
  courseId: string
  courseTitle: string
  remainingLessons: number
  remainingMinutes: number
  plannedDays: number
  projectedDaysFromNow: number
  nextElementId: string | null
  nextElementTitle: string | null
}

export interface StudyPlanSummary {
  weeklyTargetMinutes: number
  dailyEffectiveMinutes: number
  totalRemainingMinutes: number
  totalRemainingLessons: number
  estimatedWeeks: number
  slices: PlannedCourseSlice[]
}

export interface RevisionQueueItem {
  id: string
  kind: 'recall' | 'course'
  title: string
  subtitle: string
  courseId: string | null
  elementId: string | null
  recallQuestionId: string | null
  scorePercent: number | null
  reason: 'recall' | 'low_score' | 'spaced_review'
}

export interface LearningAnalyticsSummary {
  windowDays: AnalyticsWindowDays
  activeCourses: number
  completedCourses: number
  totalCompletedLessons: number
  windowCompletedLessons: number
  windowCompletedMinutes: number
  windowTargetMinutes: number
  weeklyTargetMinutes: number
  paceAttainmentPercent: number
  averageScorePercent: number | null
  scoredAssessments: number
  recallQueueCount: number
  courseBreakdowns: {
    courseId: string
    courseTitle: string
    progressPercent: number
    completedElements: number
    totalElements: number
    averageScorePercent: number | null
  }[]
}

const DEFAULT_ELEMENT_MINUTES: Record<string, number> = {
  text: 8,
  video: 12,
  pdf: 10,
  quiz: 10,
  assessment: 15,
  essay: 15,
  interactive: 12,
  package: 15,
  downloadable: 5,
}

const PACE_MULTIPLIER: Record<StudyPace, number> = {
  steady: 0.85,
  balanced: 1,
  intensive: 1.25,
}

const CADENCE_DAYS: Record<RevisionCadence, number> = {
  daily: 1,
  every_two_days: 2,
  weekly: 7,
}

/**
 * Run an async mapper over `items` with at most `limit` operations in flight.
 * Preserves input order and stops scheduling new work if `isStale()` flips true.
 */
export async function mapWithConcurrency<T, R>(
  items: readonly T[],
  limit: number,
  worker: (item: T, index: number) => Promise<R>,
  isStale?: () => boolean,
): Promise<R[]> {
  if (items.length === 0) return []
  const maxWorkers = Math.max(1, Math.min(limit, items.length))
  const results = new Array<R>(items.length)
  let nextIndex = 0

  async function runWorker(): Promise<void> {
    while (nextIndex < items.length) {
      if (isStale?.()) return
      const current = nextIndex++
      results[current] = await worker(items[current]!, current)
    }
  }

  await Promise.all(Array.from({ length: maxWorkers }, () => runWorker()))
  return results
}

export function estimateElementMinutes(element: Pick<Element, 'duration_seconds' | 'element_type'>): number {
  if (element.duration_seconds && element.duration_seconds > 0) {
    return Math.max(1, Math.round(element.duration_seconds / 60))
  }
  return DEFAULT_ELEMENT_MINUTES[element.element_type] ?? 8
}

export function buildStudyPlan(
  snapshots: readonly CourseStudySnapshot[],
  dailyGoalMinutes: number,
  studyDays: readonly StudyDay[],
  pace: StudyPace,
): StudyPlanSummary {
  const active = snapshots.filter(s => !s.enrollment.completed_at && s.remainingElements > 0)
  const daysPerWeek = Math.max(1, studyDays.length)
  const dailyEffectiveMinutes = Math.max(10, Math.round(dailyGoalMinutes * PACE_MULTIPLIER[pace]))
  const weeklyTargetMinutes = dailyEffectiveMinutes * daysPerWeek
  const totalRemainingMinutes = active.reduce((sum, s) => sum + s.remainingMinutes, 0)
  const totalRemainingLessons = active.reduce((sum, s) => sum + s.remainingElements, 0)
  const estimatedWeeks = totalRemainingMinutes > 0
    ? Math.max(1, Math.ceil(totalRemainingMinutes / weeklyTargetMinutes))
    : 0

  let cumulativeMinutes = 0
  const slices: PlannedCourseSlice[] = active.map(snap => {
    cumulativeMinutes += snap.remainingMinutes
    const plannedDays = Math.max(1, Math.ceil(snap.remainingMinutes / dailyEffectiveMinutes))
    const totalStudyDaysNeeded = Math.max(1, Math.ceil(cumulativeMinutes / dailyEffectiveMinutes))
    const projectedDaysFromNow = Math.max(1, Math.ceil((totalStudyDaysNeeded / daysPerWeek) * 7))
    return {
      courseId: snap.course.id,
      courseTitle: snap.course.title,
      remainingLessons: snap.remainingElements,
      remainingMinutes: snap.remainingMinutes,
      plannedDays,
      projectedDaysFromNow,
      nextElementId: snap.nextElement?.id ?? null,
      nextElementTitle: snap.nextElement?.title ?? null,
    }
  })

  return {
    weeklyTargetMinutes,
    dailyEffectiveMinutes,
    totalRemainingMinutes,
    totalRemainingLessons,
    estimatedWeeks,
    slices,
  }
}

export function buildRevisionQueue(
  recallQuestions: readonly SavedRecallQuestion[],
  snapshots: readonly CourseStudySnapshot[],
  cadence: RevisionCadence,
  dailyLimit: number,
  nowMs = Date.now(),
): RevisionQueueItem[] {
  const cadenceMs = CADENCE_DAYS[cadence] * 24 * 60 * 60 * 1000
  const items: RevisionQueueItem[] = []

  for (const q of recallQuestions) {
    if (Date.parse(q.due_at) > nowMs) continue
    items.push({
      id: `recall:${q.id}`,
      kind: 'recall',
      title: q.question_text,
      subtitle: q.lesson_title,
      courseId: q.course_id || null,
      elementId: q.element_id || null,
      recallQuestionId: q.id,
      scorePercent: null,
      reason: 'recall',
    })
  }

  const courseItems: RevisionCourseCandidate[] = []
  for (const snap of snapshots) {
    for (const candidate of snap.reviewCandidates) {
      if (candidate.reason === 'low_score') {
        courseItems.push(candidate)
        continue
      }
      if (!candidate.completedAt) continue
      const completedMs = Date.parse(candidate.completedAt)
      if (Number.isFinite(completedMs) && completedMs <= nowMs && nowMs - completedMs >= cadenceMs) {
        courseItems.push(candidate)
      }
    }
  }

  // Prioritize lower-score items before older spaced-review lessons.
  courseItems.sort((a, b) => {
    if (a.reason !== b.reason) return a.reason === 'low_score' ? -1 : 1
    return (a.scorePercent ?? 100) - (b.scorePercent ?? 100)
  })

  for (const candidate of courseItems) {
    items.push({
      id: candidate.key,
      kind: 'course',
      title: candidate.lessonTitle,
      subtitle: candidate.courseTitle,
      courseId: candidate.courseId,
      elementId: candidate.elementId,
      recallQuestionId: null,
      scorePercent: candidate.scorePercent,
      reason: candidate.reason,
    })
  }

  return items.slice(0, Math.max(1, dailyLimit))
}

export function buildLearningAnalytics(
  snapshots: readonly CourseStudySnapshot[],
  recallCount: number,
  windowDays: AnalyticsWindowDays,
  weeklyTargetMinutes: number,
  nowMs = Date.now(),
): LearningAnalyticsSummary {
  const cutoffMs = nowMs - windowDays * 24 * 60 * 60 * 1000
  let activeCourses = 0
  let completedCourses = 0
  let totalCompletedLessons = 0
  let windowCompletedLessons = 0
  let windowCompletedMinutes = 0
  let scoreSum = 0
  let scoredAssessments = 0

  for (const snap of snapshots) {
    if (snap.enrollment.completed_at) completedCourses++
    else activeCourses++
    totalCompletedLessons += snap.completedElements
    for (const entry of snap.completedEntries) {
      if (entry.timestampMs >= cutoffMs && entry.timestampMs <= nowMs) {
        windowCompletedLessons++
        windowCompletedMinutes += entry.minutes
      }
    }
    if (snap.averageScore !== null && snap.scoredCount > 0) {
      scoreSum += snap.averageScore * snap.scoredCount
      scoredAssessments += snap.scoredCount
    }
  }

  const windowTargetMinutes = Math.max(1, Math.round(weeklyTargetMinutes * (windowDays / 7)))
  const paceAttainmentPercent = Math.min(100, Math.round((windowCompletedMinutes / windowTargetMinutes) * 100))
  const averageScorePercent = scoredAssessments > 0 ? Math.round((scoreSum / scoredAssessments) * 100) : null

  return {
    windowDays,
    activeCourses,
    completedCourses,
    totalCompletedLessons,
    windowCompletedLessons,
    windowCompletedMinutes,
    windowTargetMinutes,
    weeklyTargetMinutes,
    paceAttainmentPercent,
    averageScorePercent,
    scoredAssessments,
    recallQueueCount: recallCount,
    courseBreakdowns: snapshots.map(snap => ({
      courseId: snap.course.id,
      courseTitle: snap.course.title,
      progressPercent: snap.progressPercent,
      completedElements: snap.completedElements,
      totalElements: snap.totalElements,
      averageScorePercent: snap.averageScore !== null ? Math.round(snap.averageScore * 100) : null,
    })),
  }
}

export function useLearningInsights() {
  const { invoke } = useLocalApi()
  const profiles = useProfiles()
  const snapshots = ref<CourseStudySnapshot[]>([])
  const loading = ref(false)
  const error = ref<string | null>(null)
  let requestGeneration = 0

  const profileScopeKey = computed(
    () => profiles.activeProfileId?.value ?? profiles.activeProfile?.value?.id ?? getProfileSessionToken() ?? null,
  )

  watch(profileScopeKey, () => {
    requestGeneration++
    snapshots.value = []
    error.value = null
    loading.value = false
  })

  async function refresh(): Promise<void> {
    const generation = ++requestGeneration
    const session = getProfileSessionToken()
    const startProfile = profileScopeKey.value
    const isStale = () =>
      generation !== requestGeneration ||
      session !== getProfileSessionToken() ||
      startProfile !== profileScopeKey.value

    loading.value = true
    error.value = null
    try {
      const [enrollments, courses] = await Promise.all([
        invoke<Enrollment[]>('list_enrollments'),
        invoke<Course[]>('list_courses'),
      ])
      if (isStale()) return

      const courseById = new Map<string, Course>()
      for (const c of courses) courseById.set(c.id, c)

      const built = await mapWithConcurrency(
        enrollments,
        INSIGHTS_FETCH_CONCURRENCY,
        async (enrollment): Promise<CourseStudySnapshot | null> => {
          const course = courseById.get(enrollment.course_id)
          if (!course) return null

          const [chapters, progressRows] = await Promise.all([
            invoke<Chapter[]>('list_chapters', { courseId: enrollment.course_id }),
            invoke<ElementProgress[]>('get_progress', { enrollmentId: enrollment.id }),
          ])
          if (isStale()) return null

          const elementGroups = await mapWithConcurrency(
            chapters,
            INSIGHTS_FETCH_CONCURRENCY,
            (ch) => invoke<Element[]>('list_elements', { chapterId: ch.id }),
            isStale,
          )
          if (isStale()) return null

          const allElements = elementGroups.flat()
          const progressByElement = new Map<string, ElementProgress>()
          for (const row of progressRows) progressByElement.set(row.element_id, row)

          let completedElements = 0
          let remainingMinutes = 0
          let completedMinutes = 0
          let scoreSum = 0
          let scoredCount = 0
          let nextElement: CourseStudySnapshot['nextElement'] = null
          const reviewCandidates: RevisionCourseCandidate[] = []
          const completedEntries: CompletedLessonEntry[] = []

          for (const el of allElements) {
            const mins = estimateElementMinutes(el)
            const row = progressByElement.get(el.id)
            const isCompleted = row?.status === 'completed'
            if (isCompleted) {
              completedElements++
              completedMinutes += mins
              const ts = completionTimestamp(row)
              if (Number.isFinite(ts)) {
                completedEntries.push({ timestampMs: ts, minutes: mins })
              }
            } else {
              remainingMinutes += mins
              if (!nextElement) {
                nextElement = {
                  id: el.id,
                  title: el.title,
                  elementType: el.element_type,
                  estimatedMinutes: mins,
                }
              }
            }

            if (row?.score != null) {
              scoreSum += row.score
              scoredCount++
              const scorePercent = Math.round(row.score * 100)
              if (scorePercent < 80) {
                reviewCandidates.push({
                  key: `course:${course.id}:${el.id}`,
                  courseId: course.id,
                  courseTitle: course.title,
                  elementId: el.id,
                  lessonTitle: el.title,
                  reason: 'low_score',
                  scorePercent,
                  completedAt: row.completed_at ?? row.updated_at ?? null,
                })
                continue
              }
            }

            if (isCompleted) {
              reviewCandidates.push({
                key: `course:${course.id}:${el.id}`,
                courseId: course.id,
                courseTitle: course.title,
                elementId: el.id,
                lessonTitle: el.title,
                reason: 'spaced_review',
                scorePercent: row?.score != null ? Math.round(row.score * 100) : null,
                completedAt: row?.completed_at ?? row?.updated_at ?? null,
              })
            }
          }

          const totalElements = allElements.length
          const remainingElements = Math.max(0, totalElements - completedElements)
          const progressPercent = totalElements === 0
            ? (enrollment.completed_at ? 100 : 0)
            : enrollment.completed_at
              ? 100
              : Math.round((completedElements / totalElements) * 100)

          return {
            enrollment,
            course,
            totalElements,
            completedElements,
            remainingElements,
            progressPercent,
            remainingMinutes,
            completedMinutes,
            averageScore: scoredCount > 0 ? scoreSum / scoredCount : null,
            scoredCount,
            nextElement,
            reviewCandidates,
            completedEntries,
          }
        },
        isStale,
      )

      if (isStale()) return
      snapshots.value = built.filter((item): item is CourseStudySnapshot => item !== null)
    } catch (e) {
      if (!isStale()) {
        error.value = e instanceof Error ? e.message : String(e)
      }
    } finally {
      if (!isStale()) {
        loading.value = false
      }
    }
  }

  return {
    snapshots,
    loading,
    error,
    refresh,
  }
}
