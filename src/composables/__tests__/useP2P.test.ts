import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { AccountStatus } from '@/types'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  account: null as AccountStatus | null,
}))

vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))

const active: AccountStatus = { roles: ['learner', 'parent'], birthdate: null, is_minor: false, activation_state: 'active', openings_available: true }
const gatedChild: AccountStatus = { roles: ['learner'], birthdate: null, is_minor: true, activation_state: 'pending_guardian', openings_available: false }

function p2pStarts() {
  return mocks.invoke.mock.calls.filter(([command]) => command === 'p2p_start').length
}

// The app shell installs autostart once, before any profile unlocks; no page
// is mounted here, which is how a guardian landing on My Children looks.
async function freshApp() {
  vi.resetModules()
  const profiles = (await import('../useProfiles')).useProfiles()
  const account = (await import('../useAccountStatus')).useAccountStatus()
  const p2p = await import('../useP2P')
  p2p.installP2PAutostart()
  return { profiles, account, p2p }
}

beforeEach(() => {
  mocks.account = active
  mocks.invoke.mockReset().mockImplementation(async command => {
    switch (command) {
      case 'unlock_profile': return { wallet: { stake_address: 'w' }, profile: { stake_address: 'p', display_name: 'Guardian' } }
      case 'get_profile_session_token': return 'profile-session-1'
      case 'get_account_status': return mocks.account
      case 'course_staff_list_my_courses': return []
      case 'p2p_status': return { is_running: false }
      default: return null
    }
  })
})

afterEach(() => vi.restoreAllMocks())

describe('P2P autostart', () => {
  it('brings the node up for an unlocked guardian without any page asking for it', async () => {
    const { profiles } = await freshApp()
    await profiles.unlockProfile('guardian', 'password')
    await vi.waitFor(() => expect(p2pStarts()).toBe(1))
  })

  it('keeps a child waiting for a guardian offline until the child chooses to link', async () => {
    mocks.account = gatedChild
    const { profiles, account } = await freshApp()
    await profiles.unlockProfile('child', 'password')
    await vi.waitFor(() => expect(account.loaded.value).toBe(true))
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(p2pStarts()).toBe(0)

    // Once the guardian activates the child, the node comes up.
    mocks.account = { ...gatedChild, activation_state: 'active', openings_available: true }
    await account.refreshAccountStatus()
    await vi.waitFor(() => expect(p2pStarts()).toBe(1))
  })

  it('starts once per unlock, however often the account status refreshes', async () => {
    const { profiles, account } = await freshApp()
    await profiles.unlockProfile('guardian', 'password')
    await vi.waitFor(() => expect(p2pStarts()).toBe(1))
    await account.refreshAccountStatus()
    await account.refreshAccountStatus()
    await new Promise(resolve => setTimeout(resolve, 0))
    expect(p2pStarts()).toBe(1)
  })

  it('starts again for the next profile after a lock', async () => {
    const { profiles } = await freshApp()
    await profiles.unlockProfile('guardian', 'password')
    await vi.waitFor(() => expect(p2pStarts()).toBe(1))
    await profiles.lockProfile()
    await profiles.unlockProfile('another', 'password')
    await vi.waitFor(() => expect(p2pStarts()).toBe(2))
  })

  it('shares one start between callers that ask at the same time', async () => {
    const { p2p } = await freshApp()
    const { start } = p2p.useP2P()
    await Promise.all([start(), start(), start()])
    expect(p2pStarts()).toBe(1)
  })
})
