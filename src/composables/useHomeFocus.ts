// Home's own view state: the goal it is narrowed to, and whether it is focused
// on learning. Both last while the app is open, so Home looks the same on the
// way back from a lesson, and both reset when the profile locks. Neither is a
// setting: focusing Home never touches the reader's focus mode, the widgets or
// their order.

import { ref } from 'vue'
import { onProfileLocked } from './useProfiles'
import type { Course, Goal, LearningPath } from '@/types'

const homeGoalId = ref<string | null>(null)
const homeFocused = ref(false)
onProfileLocked(() => {
  homeGoalId.value = null
  homeFocused.value = false
})

export function useHomeFocus() {
  return { homeGoalId, homeFocused }
}

/** Whether a course teaches a skill of the goal or of its computed path. */
export function courseServesGoal(course: Pick<Course, 'id' | 'skill_ids'>, goal: Goal, path?: LearningPath): boolean {
  const skills = new Set([...goal.goal_skill_ids, ...(path?.steps.map(step => step.skill_id) ?? [])])
  return !!course.skill_ids?.some(id => skills.has(id))
    || !!path?.steps.some(step => step.course_recs.some(rec => rec.id === course.id))
}
