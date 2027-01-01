import { useAccountStatus } from '@/composables/useAccountStatus'

/**
 * What a person must hold before a screen can show them anything. The command
 * behind the screen makes the same check and is the one that counts; this only
 * decides between the screen and an explanation. Workspaces play no part.
 *
 * - `author`: makes courses of their own.
 * - `teach`: makes courses, or helps on somebody's course.
 * - `family`: looks after a child's learning.
 */
export type RouteRight = 'author' | 'teach' | 'family'

export function hasRouteRight(right: RouteRight | undefined): boolean {
  const { isInstructor, isParent, staffCourses } = useAccountStatus()
  switch (right) {
    case undefined: return true
    case 'author': return isInstructor.value
    case 'teach': return isInstructor.value || staffCourses.value.length > 0
    case 'family': return isParent.value
  }
}
