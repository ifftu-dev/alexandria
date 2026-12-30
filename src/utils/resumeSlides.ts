import type { Course, CourseTiming, CourseTimingProgress, Enrollment } from '@/types'

export interface ResumeSlide {
  course: Course
  progress: CourseTimingProgress | null
  activityAt: string | null
}

/** Each course's most recently active enrolment, keeping `list_enrollments` order. */
export function latestEnrollments(enrollments: readonly Enrollment[]): Enrollment[] {
  const seen = new Set<string>()
  return enrollments.filter(({ course_id: id }) => !seen.has(id) && !!seen.add(id))
}

/** The timing's progress, when it measures this enrolment. */
export function progressOf(enrollment: Enrollment, timing: CourseTiming | null): CourseTimingProgress | null {
  return timing?.progress?.enrollment_id === enrollment.id ? timing.progress : null
}

export const isInProgress = (enrollment: Enrollment) => enrollment.status === 'active' && !enrollment.completed_at

/** Courses and tutorials already started and not finished, most recent first. */
export function resumeSlides(
  enrollments: readonly Enrollment[],
  courses: ReadonlyMap<string, Course>,
  timingFor: (courseId: string) => CourseTiming | null,
): ResumeSlide[] {
  return latestEnrollments(enrollments).filter(isInProgress).flatMap((enrollment) => {
    const course = courses.get(enrollment.course_id)
    if (!course) return []
    const progress = progressOf(enrollment, timingFor(course.id))
    if (progress?.completed || !(progress?.started || enrollment.last_element_id || enrollment.last_activity_at)) return []
    return [{ course, progress, activityAt: enrollment.last_activity_at ?? null }]
  })
}
