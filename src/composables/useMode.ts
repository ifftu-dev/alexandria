// Learner ⇄ Instructor mode.
//
// Instructors and course staff can switch modes. Learner mode is the default.
// The active mode is a per-profile device setting (`ui.active_mode`)
// so it survives restarts without following the user across devices.

import { computed } from 'vue'

import { useAccountStatus } from './useAccountStatus'
import { useSetting } from './useSettings'

export type AppMode = 'learner' | 'instructor'

const modeSetting = useSetting<string>('ui.active_mode')

export function useMode() {
  const { isInstructor, staffCourses } = useAccountStatus()

  const canSwitchModes = computed(() => isInstructor.value || staffCourses.value.some(course => course.capabilities.can_review))

  const mode = computed<AppMode>(() => {
    if (!canSwitchModes.value) return 'learner'
    return modeSetting.ref.value === 'instructor' ? 'instructor' : 'learner'
  })

  const isInstructorMode = computed(() => mode.value === 'instructor')

  async function setMode(next: AppMode): Promise<void> {
    if (next === 'instructor' && !canSwitchModes.value) return
    await modeSetting.set(next)
  }

  async function toggleMode(): Promise<void> {
    await setMode(mode.value === 'instructor' ? 'learner' : 'instructor')
  }

  return { mode, isInstructorMode, canSwitchModes, setMode, toggleMode }
}
