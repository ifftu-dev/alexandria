import { getProfileSessionToken } from './profileSession'
import { useAccountStatus } from './useAccountStatus'
import { useSettings } from './useSettings'

export async function profileLanding(): Promise<'/home' | '/guardian' | null> {
  const session = getProfileSessionToken()
  const account = useAccountStatus()
  const status = account.status.value ?? await account.refreshAccountStatus()
  let path: '/home' | '/guardian' = '/home'
  if (status?.activation_state === 'active' && !status.reopen_after_activation && account.isParent.value) {
    const settings = useSettings()
    try {
      if (!settings.ready.value) await settings.refresh()
      if (settings.byKey.value.get('guardian.start_screen')?.current_value === 'planner') path = '/guardian'
    } catch { /* An unavailable preference falls back to the normal home. */ }
  }
  return session && session === getProfileSessionToken() ? path : null
}
