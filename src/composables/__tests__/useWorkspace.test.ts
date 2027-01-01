import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

const mocks = vi.hoisted(() => ({
  settings: {} as Record<string, unknown>,
  writes: [] as string[],
  setRoles: vi.fn<(roles: string[]) => Promise<void>>(),
  loaded: { value: true },
  savedRoles: [] as string[],
}))

const stored = new Map<string, ReturnType<typeof ref<unknown>>>()
const setting = (key: string) => {
  if (!stored.has(key)) stored.set(key, ref(mocks.settings[key]))
  return stored.get(key)!
}
const roles = ref<string[]>(['learner'])

vi.mock('../useSettings', () => ({
  useSetting: (key: string) => ({
    ref: setting(key),
    set: async (value: unknown) => { mocks.writes.push(key); setting(key).value = value },
  }),
}))
vi.mock('../useProfiles', () => ({ onProfileLocked: () => {} }))
vi.mock('../useAccountStatus', () => ({
  useAccountStatus: () => ({
    roles,
    loaded: mocks.loaded,
    refreshAccountStatus: async () => { roles.value = mocks.savedRoles; mocks.loaded.value = true },
    hasRole: (role: string) => roles.value.includes(role),
    setAccountRoles: async (next: string[]) => { await mocks.setRoles(next); roles.value = next },
  }),
}))

async function workspaces(initial: Record<string, unknown> = {}) {
  vi.resetModules()
  stored.clear()
  mocks.loaded.value = true
  mocks.settings = { 'workspace.added': [], 'workspace.current': 'learn', 'workspace.offers_declined': [], ...initial }
  return (await import('../useWorkspace')).useWorkspace()
}

beforeEach(() => {
  mocks.writes = []
  mocks.setRoles.mockReset().mockResolvedValue()
  roles.value = ['learner']
})

describe('workspaces on this device', () => {
  it('starts with Learn alone', async () => {
    const ws = await workspaces()
    expect(ws.added.value).toEqual(['learn'])
    expect(ws.current.value).toBe('learn')
  })

  it('skips an id from a newer build and keeps it when the list changes', async () => {
    const ws = await workspaces({ 'workspace.added': ['research', 'teach'], 'workspace.current': 'research' })
    expect(ws.added.value).toEqual(['learn', 'teach'])
    expect(ws.current.value).toBe('learn')
    await ws.remove('teach')
    await ws.add('hiring')
    expect(setting('workspace.added').value).toEqual(['research', 'hiring'])
  })

  it('sets the role its commands read, and leaves it when removed', async () => {
    const ws = await workspaces()
    await ws.add('teach')
    expect(mocks.setRoles).toHaveBeenCalledExactlyOnceWith(['learner', 'instructor'])
    await ws.remove('teach')
    expect(roles.value).toEqual(['learner', 'instructor'])
    await ws.add('hiring')
    expect(mocks.setRoles).toHaveBeenCalledTimes(1)
  })

  it('reads a new profile\'s roles before asking for one', async () => {
    const ws = await workspaces()
    roles.value = ['learner']
    mocks.loaded.value = false
    mocks.savedRoles = ['learner', 'instructor']
    mocks.setRoles.mockRejectedValue(new Error('waiting for a guardian'))
    await ws.add('teach')
    expect(mocks.setRoles).not.toHaveBeenCalled()
    expect(ws.added.value).toEqual(['learn', 'teach'])
  })

  it('does not appear when the role could not be set', async () => {
    const ws = await workspaces()
    mocks.setRoles.mockRejectedValue(new Error('locked'))
    await expect(ws.add('family')).rejects.toThrow('locked')
    expect(ws.added.value).toEqual(['learn'])
  })

  it('never appears because a role arrived by invitation', async () => {
    const ws = await workspaces()
    roles.value = ['learner', 'instructor', 'parent']
    expect(ws.added.value).toEqual(['learn'])
  })

  it('touches only the list, so colour, order, tabs and start page survive removal', async () => {
    const ws = await workspaces({ 'workspace.added': ['teach'] })
    await ws.remove('teach')
    await ws.add('teach')
    expect(new Set(mocks.writes)).toEqual(new Set(['workspace.added']))
  })

  it('keeps Learn', async () => {
    const ws = await workspaces()
    await ws.remove('learn')
    expect(mocks.writes).toEqual([])
  })

  it('goes back to Learn when the open workspace is removed', async () => {
    const ws = await workspaces({ 'workspace.added': ['hiring'], 'workspace.current': 'hiring' })
    expect(ws.current.value).toBe('hiring')
    await ws.remove('hiring')
    expect(ws.current.value).toBe('learn')
  })

  it('remembers a declined offer', async () => {
    const ws = await workspaces()
    await ws.declineOffer('teach')
    expect(ws.offerDeclined('teach')).toBe(true)
    expect(ws.offerDeclined('hiring')).toBe(false)
  })
})

describe('following a screen to its workspace', () => {
  const all = { 'workspace.added': ['teach', 'hiring'] }

  it('opens the owner when it is added', async () => {
    const ws = await workspaces(all)
    ws.follow({ workspace: 'hiring' })
    expect(ws.current.value).toBe('hiring')
  })

  it('shows a screen in Learn when its workspace is not added', async () => {
    const ws = await workspaces({ ...all, 'workspace.current': 'teach' })
    ws.follow({ workspace: 'family' })
    expect(ws.current.value).toBe('learn')
  })

  it('stays put on core screens and on screens the workspace also holds', async () => {
    const ws = await workspaces({ ...all, 'workspace.current': 'teach' })
    ws.follow({ workspace: 'core' })
    ws.follow({ workspace: 'learn', alsoIn: ['teach'] })
    expect(ws.current.value).toBe('teach')
    ws.follow({ workspace: 'learn' })
    expect(ws.current.value).toBe('learn')
  })
})
