import { getProfileSessionToken } from './profileSession'
import { useAccountStatus } from './useAccountStatus'
import { useNavigationLayout } from './useNavigationLayout'
import { useSettings } from './useSettings'

/** Where a profile opens: the start page of the workspace it was last in. */
export async function profileLanding(): Promise<string | null> {
  const session = getProfileSessionToken()
  const account = useAccountStatus()
  const settings = useSettings()

  let path = '/home'
  try {
    const status = account.status.value ?? await account.refreshAccountStatus()
    if (!settings.ready.value) await settings.refresh()
    if (status?.activation_state === 'active' && !status.reopen_after_activation) {
      const { current, startPath } = useNavigationLayout()
      path = startPath(current.value)
    }
  } catch {
    /* An unavailable preference falls back to the normal home. */
  }

  return session && session === getProfileSessionToken() ? path : null
}
