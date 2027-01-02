import type { Course, CourseTiming, CourseTimingProgress, Enrollment } from '@/types'

export interface ResumeCourse<C> {
  course: C
  progress: CourseTimingProgress | null
  activityAt: string | null
}

/** The courses started and not finished, in the order of `enrollments` (most recently active first). */
export function resumeCourses<C extends Pick<Course, 'id'>>(
  courses: readonly C[], enrollments: readonly Enrollment[], timingFor: (courseId: string) => CourseTiming | null,
): ResumeCourse<C>[] {
  const byId = new Map(courses.map(course => [course.id, course]))
  const seen = new Set<string>()
  return enrollments.flatMap(enrollment => {
    if (seen.has(enrollment.course_id)) return []
    seen.add(enrollment.course_id)
    const course = byId.get(enrollment.course_id)
    if (!course || enrollment.status !== 'active' || enrollment.completed_at) return []
    const resolved = timingFor(course.id)?.progress
    const progress = resolved?.enrollment_id === enrollment.id ? resolved : null
    if (progress?.completed || !(progress?.started || enrollment.last_element_id || enrollment.last_activity_at)) return []
    return [{ course, progress, activityAt: enrollment.last_activity_at ?? null }]
  })
}
