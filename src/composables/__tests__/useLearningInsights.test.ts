import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref, type Ref } from 'vue'
import type { Course, Enrollment, SavedRecallQuestion } from '@/types'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  profileRef: null as Ref<string | null> | null,
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/useProfiles', () => {
  mocks.profileRef = ref<string | null>('profile-1')
  return {
    useProfiles: () => ({
      activeProfileId: mocks.profileRef!,
      activeProfile: computed(() => (mocks.profileRef!.value ? { id: mocks.profileRef!.value } : null)),
    }),
  }
})
vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => mocks.profileRef?.value ?? null,
}))

import {
  buildLearningAnalytics,
  buildRevisionQueue,
  buildStudyPlan,
  INSIGHTS_FETCH_CONCURRENCY,
  useLearningInsights,
  type CourseStudySnapshot,
} from '@/composables/useLearningInsights'

function makeCourse(id: string, title: string): Course {
  return {
    id,
    title,
    description: null,
    author_address: 'author',
    author_name: null,
    content_cid: null,
    thumbnail_cid: null,
    thumbnail_svg: null,
    tags: null,
    skill_ids: null,
    version: 1,
    status: 'published',
    published_at: null,
    on_chain_tx: null,
    created_at: '',
    updated_at: '',
    kind: 'course',
  }
}

function makeEnrollment(id: string, courseId: string, completedAt: string | null = null): Enrollment {
  return {
    id,
    course_id: courseId,
    enrolled_at: '2026-11-01T00:00:00Z',
    completed_at: completedAt,
    status: completedAt ? 'completed' : 'active',
    updated_at: '2026-12-10T00:00:00Z',
    course_document_cid: null,
    course_document_version: null,
    completion_policy_json: null,
    last_element_id: null,
  }
}

const NOW = Date.parse('2026-12-15T12:00:00Z')

const sampleSnapshots: CourseStudySnapshot[] = [
  {
    enrollment: makeEnrollment('enr-1', 'course-1'),
    course: makeCourse('course-1', 'Foundations of Cryptography'),
    totalElements: 6,
    completedElements: 3,
    remainingElements: 3,
    progressPercent: 50,
    remainingMinutes: 60,
    completedMinutes: 55,
    averageScore: 0.72,
    scoredCount: 1,
    nextElement: { id: 'el-4', title: 'Hash Functions', elementType: 'text', estimatedMinutes: 15 },
    reviewCandidates: [
      {
        key: 'course:course-1:el-2',
        courseId: 'course-1',
        courseTitle: 'Foundations of Cryptography',
        elementId: 'el-2',
        lessonTitle: 'Modular Arithmetic Quiz',
        reason: 'low_score',
        scorePercent: 72,
        completedAt: '2026-12-14T10:00:00Z',
      },
      {
        key: 'course:course-1:el-1',
        courseId: 'course-1',
        courseTitle: 'Foundations of Cryptography',
        elementId: 'el-1',
        lessonTitle: 'Intro to Ciphers',
        reason: 'spaced_review',
        scorePercent: null,
        completedAt: '2026-12-10T10:00:00Z',
      },
    ],
    completedEntries: [
      // Inside 7-day window: 15 + 10 = 25 min
      { timestampMs: Date.parse('2026-12-10T10:00:00Z'), minutes: 15 },
      { timestampMs: Date.parse('2026-12-14T10:00:00Z'), minutes: 10 },
      // Future-dated completion: must be excluded from all windows
      { timestampMs: Date.parse('2026-12-20T10:00:00Z'), minutes: 30 },
    ],
  },
  {
    enrollment: makeEnrollment('enr-2', 'course-2', '2026-11-20T00:00:00Z'),
    course: makeCourse('course-2', 'Network Basics'),
    totalElements: 4,
    completedElements: 4,
    remainingElements: 0,
    progressPercent: 100,
    remainingMinutes: 0,
    completedMinutes: 40,
    averageScore: 0.94,
    scoredCount: 1,
    nextElement: null,
    reviewCandidates: [],
    completedEntries: [
      // Inside 30-day window, outside 7-day window
      { timestampMs: Date.parse('2026-11-20T00:00:00Z'), minutes: 40 },
      // Old/out-of-window completion (beyond 90 days)
      { timestampMs: Date.parse('2026-08-01T00:00:00Z'), minutes: 50 },
    ],
  },
]

describe('useLearningInsights pure builders', () => {
  it('builds a study plan from active courses and adjusts with pace & study days', () => {
    const balanced = buildStudyPlan(sampleSnapshots, 30, ['mon', 'wed', 'fri'], 'balanced')
    expect(balanced.weeklyTargetMinutes).toBe(90)
    expect(balanced.totalRemainingLessons).toBe(3)
    expect(balanced.slices).toHaveLength(1)
    expect(balanced.slices[0]?.nextElementId).toBe('el-4')
    expect(balanced.slices[0]?.plannedDays).toBe(2)

    const intensive = buildStudyPlan(sampleSnapshots, 30, ['mon', 'wed', 'fri'], 'intensive')
    expect(intensive.dailyEffectiveMinutes).toBe(38)
    expect(intensive.weeklyTargetMinutes).toBe(114)
  })

  it('builds a revision queue prioritizing recall & low-score items and respecting cadence/limit', () => {
    const recalls: SavedRecallQuestion[] = [
      {
        id: 'q-1',
        course_id: 'course-1',
        element_id: 'el-1',
        lesson_title: 'Intro to Ciphers',
        question_text: 'Why is a one-time pad unbreakable?',
        answer: null,
        note_id: null,
        due_at: '2026-01-01T00:00:00Z',
      },
    ]

    const later = { ...recalls[0]!, id: 'q-2', due_at: '2100-01-01T00:00:00Z' }
    const weekly = buildRevisionQueue([...recalls, later], sampleSnapshots, 'weekly', 10, NOW)
    expect(weekly.map(item => item.id)).toEqual(['recall:q-1', 'course:course-1:el-2'])

    const capped = buildRevisionQueue(recalls, sampleSnapshots, 'daily', 2, NOW)
    expect(capped).toHaveLength(2)
    expect(capped[0]?.kind).toBe('recall')
    expect(capped[1]?.reason).toBe('low_score')
  })

  it('filters analytics minutes and lesson counts by window, excludes future and out-of-window completions, and aligns denominators', () => {
    // 7-day window: only Dec 10 (15m) and Dec 14 (10m) count -> 25m vs 100m target = 25%
    const week = buildLearningAnalytics(sampleSnapshots, 1, 7, 100, NOW)
    expect(week.windowCompletedLessons).toBe(2)
    expect(week.windowCompletedMinutes).toBe(25)
    expect(week.windowTargetMinutes).toBe(100)
    expect(week.paceAttainmentPercent).toBe(25)

    // 30-day window: Dec 10 (15m) + Dec 14 (10m) + Nov 20 (40m) = 65m; future Dec 20 & old Aug 1 excluded
    const month = buildLearningAnalytics(sampleSnapshots, 1, 30, 100, NOW)
    expect(month.windowCompletedLessons).toBe(3)
    expect(month.windowCompletedMinutes).toBe(65)
    expect(month.windowTargetMinutes).toBe(Math.round(100 * (30 / 7)))
    expect(month.paceAttainmentPercent).toBe(Math.round((65 / month.windowTargetMinutes) * 100))

    // 90-day window: old Aug 1 (>90d) and future Dec 20 still excluded
    const quarter = buildLearningAnalytics(sampleSnapshots, 1, 90, 100, NOW)
    expect(quarter.windowCompletedLessons).toBe(3)
    expect(quarter.windowCompletedMinutes).toBe(65)
  })
})

describe('useLearningInsights async behavior', () => {
  beforeEach(() => {
    mocks.invoke.mockReset()
    mocks.profileRef!.value = 'profile-1'
  })

  it('surfaces API failures via error state instead of silently swallowing them', async () => {
    mocks.invoke.mockRejectedValueOnce(new Error('db unavailable'))
    const insights = useLearningInsights()
    await insights.refresh()
    expect(insights.error.value).toContain('db unavailable')
    expect(insights.snapshots.value).toEqual([])
  })

  it('bounds chapter element fetch concurrency to INSIGHTS_FETCH_CONCURRENCY', async () => {
    const chapters = Array.from({ length: 10 }, (_, i) => ({
      id: `ch-${i}`,
      course_id: 'course-1',
      title: `Chapter ${i}`,
      position: i,
    }))
    let activeElements = 0
    let maxConcurrentElements = 0

    mocks.invoke.mockImplementation(async (cmd) => {
      if (cmd === 'list_enrollments') return [makeEnrollment('enr-1', 'course-1')]
      if (cmd === 'list_courses') return [makeCourse('course-1', 'Course 1')]
      if (cmd === 'list_chapters') return chapters
      if (cmd === 'get_progress') return []
      if (cmd === 'list_elements') {
        activeElements++
        maxConcurrentElements = Math.max(maxConcurrentElements, activeElements)
        await new Promise(resolve => setTimeout(resolve, 5))
        activeElements--
        return []
      }
      return []
    })

    const insights = useLearningInsights()
    await insights.refresh()
    expect(insights.error.value).toBeNull()
    expect(maxConcurrentElements).toBeGreaterThan(1)
    expect(maxConcurrentElements).toBeLessThanOrEqual(INSIGHTS_FETCH_CONCURRENCY)
  })

  it('drops stale in-flight results and clears snapshots when profile locks or switches', async () => {
    let resolveEnrollments!: (val: Enrollment[]) => void
    const pendingEnrollments = new Promise<Enrollment[]>(resolve => { resolveEnrollments = resolve })

    mocks.invoke.mockImplementation(async (cmd) => {
      if (cmd === 'list_enrollments') return pendingEnrollments
      if (cmd === 'list_courses') return [makeCourse('course-1', 'Course 1')]
      return []
    })

    const insights = useLearningInsights()
    const run = insights.refresh()
    // Lock/switch profile before in-flight request finishes
    mocks.profileRef!.value = 'profile-2'
    await Promise.resolve()

    resolveEnrollments([makeEnrollment('enr-1', 'course-1')])
    await run

    expect(insights.snapshots.value).toEqual([])
    expect(insights.loading.value).toBe(false)
  })
})
