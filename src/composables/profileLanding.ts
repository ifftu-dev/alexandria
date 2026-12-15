import { getProfileSessionToken } from './profileSession'
import { useAccountStatus } from './useAccountStatus'
import { useMode } from './useMode'
import { useSettings } from './useSettings'
import { isLandingPermitted, type NavSurfaceRole } from './useNavigationLayout'

export async function profileLanding(): Promise<string | null> {
  const session = getProfileSessionToken()
  const account = useAccountStatus()
  const modeApi = useMode()
  const status = account.status.value ?? await account.refreshAccountStatus()
  const settings = useSettings()

  let path = '/home'
  try {
    if (!settings.ready.value) await settings.refresh()
    const role: NavSurfaceRole = modeApi.mode?.value
      ?? (modeApi.isInstructorMode.value
        ? 'instructor'
        : account.isParent.value
          ? 'guardian'
          : 'learner')

    const configured = settings.byKey.value.get('nav.landing_page')?.current_value ?? 'auto'
    if (configured !== 'auto' && isLandingPermitted(configured, role, account.isInstructor.value)) {
      path = configured
    } else if (role === 'instructor') {
      path = account.isInstructor.value ? '/instructor' : '/instructor/courses'
    } else if (
      role === 'guardian'
      && status?.activation_state === 'active'
      && !status.reopen_after_activation
      && account.isParent.value
    ) {
      path = settings.byKey.value.get('guardian.start_screen')?.current_value === 'planner'
        ? '/guardian?tab=planner'
        : '/guardian?tab=notebooks'
    }
  } catch {
    /* An unavailable preference falls back to the normal home. */
  }

  return session && session === getProfileSessionToken() ? path : null
}
