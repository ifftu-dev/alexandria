import { describe, expect, it } from 'vitest'
import {
  buildLearningAnalytics,
  buildRevisionQueue,
  buildStudyPlan,
  type CourseStudySnapshot,
} from '@/composables/useLearningInsights'
import type { Course, Enrollment, SavedRecallQuestion } from '@/types'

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
    completedElements: 2,
    remainingElements: 4,
    progressPercent: 33,
    remainingMinutes: 60,
    completedMinutes: 30,
    averageScore: 0.72,
    scoredCount: 1,
    nextElement: { id: 'el-3', title: 'Hash Functions', elementType: 'text', estimatedMinutes: 15 },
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
    recentCompletedTimestamps: [
      Date.parse('2026-12-10T10:00:00Z'),
      Date.parse('2026-12-14T10:00:00Z'),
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
    recentCompletedTimestamps: [Date.parse('2026-11-20T00:00:00Z')],
  },
]

describe('useLearningInsights pure builders', () => {
  it('builds a study plan from active courses and adjusts with pace & study days', () => {
    const balanced = buildStudyPlan(sampleSnapshots, 30, ['mon', 'wed', 'fri'], 'balanced')
    expect(balanced.weeklyTargetMinutes).toBe(90)
    expect(balanced.totalRemainingLessons).toBe(4)
    expect(balanced.slices).toHaveLength(1)
    expect(balanced.slices[0]?.nextElementId).toBe('el-3')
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
      },
    ]

    // Weekly cadence excludes el-1 (5 days old) but keeps recall + low-score el-2
    const weekly = buildRevisionQueue(recalls, sampleSnapshots, 'weekly', 10, NOW)
    expect(weekly.map(item => item.id)).toEqual(['recall:q-1', 'course:course-1:el-2'])

    // Daily cadence includes all 3 items, capped by dailyLimit=2
    const capped = buildRevisionQueue(recalls, sampleSnapshots, 'daily', 2, NOW)
    expect(capped).toHaveLength(2)
    expect(capped[0]?.kind).toBe('recall')
    expect(capped[1]?.reason).toBe('low_score')
  })

  it('computes window-scoped analytics from real course snapshots', () => {
    const week = buildLearningAnalytics(sampleSnapshots, 1, 7, 150, NOW)
    expect(week.activeCourses).toBe(1)
    expect(week.completedCourses).toBe(1)
    expect(week.windowCompletedLessons).toBe(2)
    expect(week.averageScorePercent).toBe(83)
    expect(week.recallQueueCount).toBe(1)

    const month = buildLearningAnalytics(sampleSnapshots, 1, 30, 150, NOW)
    expect(month.windowCompletedLessons).toBe(3)
    expect(month.courseBreakdowns).toHaveLength(2)
  })
})
