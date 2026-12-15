// Learner ⇄ Instructor ⇄ Guardian surface mode.
//
// Multi-role users (instructors, course staff, and parents/guardians) can
// explicitly switch between their permitted surfaces. The active mode is a
// per-profile device setting (`ui.active_mode`) so it survives restarts
// without following the user across devices.

import { computed } from 'vue'

import { useAccountStatus } from './useAccountStatus'
import { useSetting, useSettings } from './useSettings'

export type AppMode = 'learner' | 'instructor' | 'guardian'

const modeSetting = useSetting<string>('ui.active_mode')

export function useMode() {
  const { isInstructor, isParent, staffCourses } = useAccountStatus()
  const { byKey } = useSettings()

  const canInstructorMode = computed(
    () => isInstructor.value || staffCourses.value.some((course) => course.capabilities.can_review),
  )
  const canGuardianMode = computed(() => isParent.value)

  const availableModes = computed<AppMode[]>(() => {
    const out: AppMode[] = ['learner']
    if (canInstructorMode.value) out.push('instructor')
    if (canGuardianMode.value) out.push('guardian')
    return out
  })

  const canSwitchModes = computed(() => availableModes.value.length > 1)

  const mode = computed<AppMode>(() => {
    const entry = byKey.value.get('ui.active_mode')
    const raw = modeSetting.ref.value
    const explicitlyChosen = entry ? !entry.is_default : raw !== null && raw !== ''

    if (explicitlyChosen) {
      if (raw === 'instructor' && canInstructorMode.value) return 'instructor'
      if (raw === 'guardian' && canGuardianMode.value) return 'guardian'
      if (raw === 'learner') return 'learner'
    }

    // Default when the user has not explicitly picked a mode yet: parents start
    // on the guardian surface, while non-parents start on learner.
    if (canGuardianMode.value) return 'guardian'
    return 'learner'
  })

  const isInstructorMode = computed(() => mode.value === 'instructor')
  const isGuardianMode = computed(() => mode.value === 'guardian')

  async function setMode(next: AppMode): Promise<void> {
    if (next === 'instructor' && !canInstructorMode.value) return
    if (next === 'guardian' && !canGuardianMode.value) return
    await modeSetting.set(next)
  }

  async function toggleMode(): Promise<void> {
    const modes = availableModes.value
    if (modes.length <= 1) return
    const idx = modes.indexOf(mode.value)
    const next = modes[(idx + 1) % modes.length] ?? 'learner'
    await setMode(next)
  }

  return {
    mode,
    isInstructorMode,
    isGuardianMode,
    canInstructorMode,
    canGuardianMode,
    availableModes,
    canSwitchModes,
    setMode,
    toggleMode,
  }
}
