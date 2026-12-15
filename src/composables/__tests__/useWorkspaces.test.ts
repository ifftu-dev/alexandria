import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { SettingEntry } from '../useSettings'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, callback: () => Promise<void>) => Promise<() => void>>(),
  profileLockedCallbacks: [] as Array<() => void>,
}))

vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('../useProfiles', () => ({
  onProfileLocked: (cb: () => void) => {
    mocks.profileLockedCallbacks.push(cb)
    return () => {
      const idx = mocks.profileLockedCallbacks.indexOf(cb)
      if (idx >= 0) mocks.profileLockedCallbacks.splice(idx, 1)
    }
  },
}))

function makeEntry(overrides: Partial<SettingEntry> & { key: string }): SettingEntry {
  return {
    scope: 'sync',
    category: 'Workspaces',
    label: overrides.key,
    description: '',
    kind: 'string',
    default_value: '',
    current_value: '',
    is_default: true,
    ...overrides,
  }
}

function buildWorkspaceEntries(
  listJson = '[]',
  activeId = 'all',
): SettingEntry[] {
  return [
    makeEntry({
      key: 'workspaces.list',
      kind: 'json',
      default_value: '[]',
      current_value: listJson,
      is_default: listJson === '[]',
    }),
    makeEntry({
      key: 'workspaces.active_id',
      scope: 'device',
      default_value: 'all',
      current_value: activeId,
      is_default: activeId === 'all',
    }),
  ]
}

let store: SettingEntry[] = []

function triggerProfileLock() {
  for (const cb of [...mocks.profileLockedCallbacks]) cb()
}

beforeEach(() => {
  vi.resetModules()
  mocks.profileLockedCallbacks.length = 0
  store = buildWorkspaceEntries()
  mocks.listen.mockReset().mockResolvedValue(() => {})
  mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
    if (cmd === 'list_settings') return store.map((e) => ({ ...e }))
    if (cmd === 'set_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = String(args.value)
        target.is_default = target.current_value === target.default_value
      }
      return null
    }
    if (cmd === 'reset_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = target.default_value
        target.is_default = true
      }
      return null
    }
    return null
  })
})

describe('useWorkspaces', () => {
  it('filters courses, goals, and classrooms and restores everything on All Learning', async () => {
    const { useSettings } = await import('../useSettings')
    const { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } = await import('../useWorkspaces')
    await useSettings().initialize()

    const ws = useWorkspaces()
    const created = await ws.createWorkspace({
      name: 'STEM Term',
      course_ids: ['course-1'],
      goal_ids: ['goal-1'],
      classroom_ids: ['room-1'],
    })
    expect(created).not.toBeNull()

    await ws.switchWorkspace(created!.id)
    expect(ws.activeWorkspaceId.value).toBe(created!.id)
    expect(ws.isFiltered.value).toBe(true)

    expect(ws.includesCourse('course-1')).toBe(true)
    expect(ws.includesCourse('course-2')).toBe(false)
    expect(ws.includesGoal('goal-1')).toBe(true)
    expect(ws.includesGoal('goal-2')).toBe(false)
    expect(ws.includesClassroom('room-1')).toBe(true)
    expect(ws.includesClassroom('room-2')).toBe(false)

    await ws.switchWorkspace(ALL_LEARNING_WORKSPACE_ID)
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
    expect(ws.isFiltered.value).toBe(false)
    expect(ws.includesCourse('course-2')).toBe(true)
    expect(ws.includesGoal('goal-2')).toBe(true)
    expect(ws.includesClassroom('room-2')).toBe(true)
  })

  it('clears persisted active_id on delete and never reactivates when recreating the same name', async () => {
    const { useSettings } = await import('../useSettings')
    const { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } = await import('../useWorkspaces')
    await useSettings().initialize()

    const ws = useWorkspaces()
    const first = await ws.createWorkspace({
      name: 'Exam Prep',
      course_ids: ['course-1'],
    })
    expect(first).not.toBeNull()
    await ws.switchWorkspace(first!.id)
    expect(store.find((e) => e.key === 'workspaces.active_id')?.current_value).toBe(first!.id)

    await ws.deleteWorkspace(first!.id)
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
    expect(store.find((e) => e.key === 'workspaces.active_id')?.current_value).toBe(ALL_LEARNING_WORKSPACE_ID)

    const recreated = await ws.createWorkspace({
      name: 'Exam Prep',
      course_ids: ['course-2'],
    })
    expect(recreated).not.toBeNull()
    expect(recreated!.id).not.toBe(first!.id)
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
    expect(ws.includesCourse('course-1')).toBe(true)
    expect(ws.includesCourse('course-2')).toBe(true)
  })

  it('does not silently reactivate even when active_id holds a stale deleted id from another device', async () => {
    store = buildWorkspaceEntries('[]', 'ws-exam-prep')
    const { useSettings } = await import('../useSettings')
    const { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } = await import('../useWorkspaces')
    await useSettings().initialize()

    const ws = useWorkspaces()
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
    expect(ws.includesClassroom('room-1')).toBe(true)

    const recreated = await ws.createWorkspace({ name: 'Exam Prep' })
    expect(recreated).not.toBeNull()
    expect(recreated!.id).not.toBe('ws-exam-prep')
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
  })

  it('serializes concurrent creates without losing either workspace', async () => {
    const { useSettings } = await import('../useSettings')
    const { useWorkspaces } = await import('../useWorkspaces')
    await useSettings().initialize()

    const ws = useWorkspaces()
    const [a, b] = await Promise.all([
      ws.createWorkspace({ name: 'Alpha', course_ids: ['c-1'] }),
      ws.createWorkspace({ name: 'Beta', classroom_ids: ['r-1'] }),
    ])
    expect(a).not.toBeNull()
    expect(b).not.toBeNull()
    expect(ws.customWorkspaces.value.map((w) => w.name)).toEqual(['Alpha', 'Beta'])
  })

  it('rejects writes when settings are not available and isolates profile lock/switch', async () => {
    const { useSettings, clearSettingsCache } = await import('../useSettings')
    const { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } = await import('../useWorkspaces')
    const ws = useWorkspaces()

    // Before initialize(), settings keys are unavailable -> must reject honestly.
    await expect(ws.createWorkspace({ name: 'Unready' })).rejects.toThrow(/not available/)

    await useSettings().initialize()
    const created = await ws.createWorkspace({ name: 'Profile A View', course_ids: ['c-a'] })
    await ws.switchWorkspace(created!.id)
    expect(ws.activeWorkspaceId.value).toBe(created!.id)

    // Lock Profile A: clears settings cache and resets workspace state to All Learning.
    triggerProfileLock()
    clearSettingsCache()
    expect(ws.customWorkspaces.value).toEqual([])
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
    expect(ws.includesCourse('c-b')).toBe(true)

    // Unlock Profile B with its own workspaces.
    store = buildWorkspaceEntries(
      JSON.stringify([
        {
          id: 'ws-profile-b-1',
          name: 'Profile B View',
          description: '',
          color: 'emerald',
          course_ids: ['c-b'],
          goal_ids: [],
          classroom_ids: ['r-b'],
          created_at: '2026-01-01T00:00:00.000Z',
        },
      ]),
      'ws-profile-b-1',
    )
    await useSettings().initialize()
    expect(ws.customWorkspaces.value.map((w) => w.id)).toEqual(['ws-profile-b-1'])
    expect(ws.activeWorkspaceId.value).toBe('ws-profile-b-1')
    expect(ws.includesClassroom('r-b')).toBe(true)
    expect(ws.includesClassroom('r-a')).toBe(false)
  })

  it('returns null without corrupting list when updating a deleted workspace id', async () => {
    const { useSettings } = await import('../useSettings')
    const { useWorkspaces } = await import('../useWorkspaces')
    await useSettings().initialize()

    const ws = useWorkspaces()
    const updated = await ws.updateWorkspace('ws-missing', { name: 'Ghost' })
    expect(updated).toBeNull()
    expect(ws.customWorkspaces.value).toEqual([])
  })
})
