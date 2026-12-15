import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'

const storeState = vi.hoisted(() => ({
  lockListeners: [] as Array<() => void>,
  profileGeneration: 0,
  setCalls: [] as Array<{ key: string; value: unknown; generation: number }>,
  resetCalls: [] as string[],
  setImpl: null as ((key: string, value: unknown) => Promise<void>) | null,
}))

const mockEntries = ref(new Map<string, SettingEntry>())
const mockReady = ref(true)
const mockLoading = ref(false)

function triggerProfileLock() {
  storeState.profileGeneration += 1
  mockEntries.value = new Map()
  mockReady.value = false
  for (const listener of storeState.lockListeners) {
    listener()
  }
}

vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: (cb: () => void) => {
    storeState.lockListeners.push(cb)
  },
}))

vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({
    byKey: computed(() => mockEntries.value),
    ready: mockReady,
    loading: mockLoading,
  }),
  useSetting: <T>(key: string) => {
    const local = computed<T | null>(() => {
      const entry = mockEntries.value.get(key)
      if (!entry) return null
      if (entry.kind === 'bool') return (entry.current_value === 'true') as T
      if (entry.kind === 'json') return JSON.parse(entry.current_value) as T
      return entry.current_value as T
    })
    return {
      get value() {
        return local.value
      },
      ref: local,
      set: async (next: T) => {
        const gen = storeState.profileGeneration
        storeState.setCalls.push({ key, value: next, generation: gen })
        if (storeState.setImpl) {
          await storeState.setImpl(key, next)
        }
        // Mirrors useSettings.ts cacheGeneration guard on profile lock.
        if (gen !== storeState.profileGeneration) return
        const existing = mockEntries.value.get(key)
        if (existing) {
          const encoded = existing.kind === 'json' ? JSON.stringify(next) : String(next)
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: encoded, is_default: false })
          mockEntries.value = copy
        }
      },
      reset: async () => {
        const gen = storeState.profileGeneration
        storeState.resetCalls.push(key)
        if (gen !== storeState.profileGeneration) return
        const existing = mockEntries.value.get(key)
        if (existing) {
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: existing.default_value, is_default: true })
          mockEntries.value = copy
        }
      },
    }
  },
}))

import {
  ROLE_PREFERENCE_KEYS,
  STANDALONE_NEW_SETTING_KEYS,
  normalizeChildViewOverrides,
  normalizeClassroomOverrides,
  normalizeEnum,
  useRolePreference,
} from './rolePreferences'

function seedEntry(entry: SettingEntry) {
  const copy = new Map(mockEntries.value)
  copy.set(entry.key, entry)
  mockEntries.value = copy
}

beforeEach(() => {
  mockEntries.value = new Map()
  mockReady.value = true
  mockLoading.value = false
  storeState.setCalls = []
  storeState.resetCalls = []
  storeState.setImpl = null
})

describe('rolePreferences definitions and normalizers', () => {
  it('declares unique standalone new setting keys for tracks 12–14', () => {
    const keys = STANDALONE_NEW_SETTING_KEYS.map((d) => d.key)
    expect(new Set(keys).size).toBe(keys.length)
    expect(keys).toEqual(
      expect.arrayContaining([
        'instructor.dashboard_density',
        'instructor.dashboard_sort',
        'instructor.dashboard_show_drafts',
        'classrooms.default_channel_type',
        'classrooms.member_panel_default',
        'classrooms.classroom_overrides',
        'guardian.child_view_overrides',
        'organisations.show_revoked_grants',
      ]),
    )
  })

  it('normalizes closed-set enums and drops invalid override shapes', () => {
    expect(normalizeEnum('compact', ['comfortable', 'compact'] as const, 'comfortable')).toBe('compact')
    expect(normalizeEnum('bogus', ['comfortable', 'compact'] as const, 'comfortable')).toBe('comfortable')

    expect(
      normalizeClassroomOverrides({
        room1: { pinned: true, compact_messages: false, default_channel_type: 'announcement' },
        room2: { pinned: 'yes', default_channel_type: 'invalid' },
        '': { pinned: true },
      }),
    ).toEqual({
      room1: { pinned: true, compact_messages: false, default_channel_type: 'announcement' },
    })

    expect(
      normalizeChildViewOverrides({
        link1: { default_tab: 'submissions' },
        link2: { default_tab: 'nonexistent' },
      }),
    ).toEqual({
      link1: { default_tab: 'submissions' },
    })
  })
})

describe('useRolePreference', () => {
  it('tracks inherited default vs custom override and persists registered keys via useSetting', async () => {
    seedEntry({
      key: 'guardian.start_screen',
      scope: 'sync',
      category: 'Guardian',
      label: 'Guardian start screen',
      description: '',
      kind: 'string',
      default_value: 'notebooks',
      current_value: 'notebooks',
      is_default: true,
    })

    const pref = useRolePreference(ROLE_PREFERENCE_KEYS.GUARDIAN_START_SCREEN)
    expect(pref.isRegistered.value).toBe(true)
    expect(pref.available.value).toBe(true)
    expect(pref.value.value).toBe('notebooks')
    expect(pref.provenance.value).toBe('inherited_default')

    await pref.set('planner')
    expect(storeState.setCalls).toEqual([
      { key: 'guardian.start_screen', value: 'planner', generation: storeState.profileGeneration },
    ])
    expect(pref.value.value).toBe('planner')
    expect(pref.provenance.value).toBe('custom_override')

    await pref.reset()
    expect(storeState.resetCalls).toEqual(['guardian.start_screen'])
    expect(pref.value.value).toBe('notebooks')
    expect(pref.provenance.value).toBe('inherited_default')
  })

  it('rejects writes honestly when a key is unregistered or still loading (no fake fallback)', async () => {
    const pref = useRolePreference(ROLE_PREFERENCE_KEYS.INSTRUCTOR_DASHBOARD_DENSITY)
    expect(pref.isRegistered.value).toBe(false)
    expect(pref.available.value).toBe(false)
    expect(pref.value.value).toBe('comfortable')

    await expect(pref.set('compact')).rejects.toThrow(/not available/i)
    await expect(pref.reset()).rejects.toThrow(/not available/i)
    expect(pref.value.value).toBe('comfortable')
    expect(pref.isOverride.value).toBe(false)

    mockReady.value = false
    mockLoading.value = true
    expect(pref.loading.value).toBe(true)
    expect(pref.available.value).toBe(false)
    await expect(pref.set('compact')).rejects.toThrow(/still loading/i)
  })

  it('serializes rapid concurrent JSON updates without losing edits and recovers after a save error', async () => {
    seedEntry({
      key: 'classrooms.classroom_overrides',
      scope: 'sync',
      category: 'Classrooms',
      label: 'Per-classroom personal overrides',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: '{}',
      is_default: true,
    })

    let releaseFirst!: () => void
    const firstGate = new Promise<void>((resolve) => {
      releaseFirst = resolve
    })
    let callNum = 0
    storeState.setImpl = async () => {
      callNum += 1
      if (callNum === 1) await firstGate
      if (callNum === 3) throw new Error('disk full')
    }

    const pref = useRolePreference(ROLE_PREFERENCE_KEYS.CLASSROOMS_OVERRIDES, normalizeClassroomOverrides)

    // Fire two rapid concurrent updates before the first write settles.
    const p1 = pref.update((cur) => ({ ...cur, room1: { ...(cur.room1 ?? {}), pinned: true } }))
    const p2 = pref.update((cur) => ({ ...cur, room1: { ...(cur.room1 ?? {}), compact_messages: true } }))

    expect(pref.saving.value).toBe(true)
    releaseFirst()
    await Promise.all([p1, p2])

    expect(pref.saving.value).toBe(false)
    expect(pref.value.value).toEqual({
      room1: { pinned: true, compact_messages: true },
    })

    // A failing write rejects honestly and does not poison subsequent queued updates.
    await expect(
      pref.update((cur) => ({ ...cur, room2: { pinned: true } })),
    ).rejects.toThrow('disk full')
    expect(pref.value.value).toEqual({
      room1: { pinned: true, compact_messages: true },
    })

    await pref.update((cur) => ({ ...cur, room1: { ...(cur.room1 ?? {}), default_channel_type: 'announcement' } }))
    expect(pref.value.value).toEqual({
      room1: { pinned: true, compact_messages: true, default_channel_type: 'announcement' },
    })
  })

  it('cancels queued writes and clears saving state across profile lock/switch when old write resolves', async () => {
    expect(storeState.lockListeners.length).toBeGreaterThan(0)
    seedEntry({
      key: 'classrooms.classroom_overrides',
      scope: 'sync',
      category: 'Classrooms',
      label: 'Per-classroom personal overrides',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: '{}',
      is_default: true,
    })

    let markOldStarted!: () => void
    const oldWriteStarted = new Promise<void>((resolve) => {
      markOldStarted = resolve
    })
    let releaseOldWrite!: () => void
    const oldGate = new Promise<void>((resolve) => {
      releaseOldWrite = resolve
    })
    storeState.setImpl = async () => {
      markOldStarted()
      await oldGate
    }

    const pref = useRolePreference(ROLE_PREFERENCE_KEYS.CLASSROOMS_OVERRIDES, normalizeClassroomOverrides)
    const queuedUpdater = vi.fn((cur: Record<string, { pinned?: boolean; compact_messages?: boolean }>) => ({
      ...cur,
      roomA: { ...(cur.roomA ?? {}), compact_messages: true },
    }))

    const p1 = pref.update((cur) => ({ ...cur, roomA: { pinned: true } }))
    const p2 = pref.update(queuedUpdater)
    const p2Outcome = p2.then(
      () => ({ ok: true as const }),
      (err: unknown) => ({ ok: false as const, err }),
    )
    expect(pref.saving.value).toBe(true)

    // Ensure p1 is genuinely in-flight inside setting.set while p2 is still queued.
    await oldWriteStarted
    expect(storeState.setCalls).toHaveLength(1)
    expect(queuedUpdater).not.toHaveBeenCalled()

    // Lock Profile A and hydrate Profile B before p1 settles.
    triggerProfileLock()
    expect(pref.saving.value).toBe(false)

    seedEntry({
      key: 'classrooms.classroom_overrides',
      scope: 'sync',
      category: 'Classrooms',
      label: 'Per-classroom personal overrides',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: JSON.stringify({ roomB: { pinned: true } }),
      is_default: false,
    })
    mockReady.value = true
    storeState.setImpl = null

    expect(pref.saving.value).toBe(false)
    expect(pref.value.value).toEqual({ roomB: { pinned: true } })

    // Settle Profile A's in-flight write: p2 must cancel without invoking queuedUpdater or set.
    releaseOldWrite()
    await p1
    const p2Result = await p2Outcome
    expect(p2Result.ok).toBe(false)
    if (!p2Result.ok) {
      expect(String(p2Result.err)).toMatch(/profile locked/i)
    }

    expect(queuedUpdater).not.toHaveBeenCalled()
    expect(storeState.setCalls).toHaveLength(1)
    expect(pref.value.value).toEqual({ roomB: { pinned: true } })
    expect(pref.saving.value).toBe(false)

    // Profile B writes continue working cleanly.
    await pref.update((cur) => ({ ...cur, roomB: { ...(cur.roomB ?? {}), compact_messages: true } }))
    expect(pref.value.value).toEqual({ roomB: { pinned: true, compact_messages: true } })
    expect(pref.saving.value).toBe(false)
  })

  it('isolates Profile B saving state and data when Profile A in-flight write rejects after switch', async () => {
    seedEntry({
      key: 'classrooms.classroom_overrides',
      scope: 'sync',
      category: 'Classrooms',
      label: 'Per-classroom personal overrides',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: '{}',
      is_default: true,
    })

    let markOldStarted!: () => void
    const oldWriteStarted = new Promise<void>((resolve) => {
      markOldStarted = resolve
    })
    let rejectOldWrite!: (err: Error) => void
    const oldGate = new Promise<void>((_, reject) => {
      rejectOldWrite = reject
    })
    let markProfileBStarted!: () => void
    const profileBStarted = new Promise<void>((resolve) => {
      markProfileBStarted = resolve
    })
    let releaseProfileBWrite!: () => void
    const profileBGate = new Promise<void>((resolve) => {
      releaseProfileBWrite = resolve
    })

    const profileAGen = storeState.profileGeneration
    storeState.setImpl = async () => {
      if (storeState.profileGeneration === profileAGen) {
        markOldStarted()
        await oldGate
      } else {
        markProfileBStarted()
        await profileBGate
      }
    }

    const pref = useRolePreference(ROLE_PREFERENCE_KEYS.CLASSROOMS_OVERRIDES, normalizeClassroomOverrides)
    const queuedUpdater = vi.fn((cur: Record<string, { pinned?: boolean; compact_messages?: boolean }>) => ({
      ...cur,
      roomA: { ...(cur.roomA ?? {}), compact_messages: true },
    }))
    const pA1 = pref.update((cur) => ({ ...cur, roomA: { pinned: true } }))
    const pA2 = pref.update(queuedUpdater)
    const pA1Outcome = pA1.then(
      () => ({ ok: true as const }),
      (err: unknown) => ({ ok: false as const, err }),
    )
    const pA2Outcome = pA2.then(
      () => ({ ok: true as const }),
      (err: unknown) => ({ ok: false as const, err }),
    )
    expect(pref.saving.value).toBe(true)

    // Ensure Profile A's first write is genuinely in-flight before locking.
    await oldWriteStarted

    // Switch to Profile B and start Profile B's own in-flight write before Profile A rejects.
    triggerProfileLock()
    expect(pref.saving.value).toBe(false)

    seedEntry({
      key: 'classrooms.classroom_overrides',
      scope: 'sync',
      category: 'Classrooms',
      label: 'Per-classroom personal overrides',
      description: '',
      kind: 'json',
      default_value: '{}',
      current_value: JSON.stringify({ roomB: { pinned: true } }),
      is_default: false,
    })
    mockReady.value = true

    const pB = pref.update((cur) => ({ ...cur, roomB: { ...(cur.roomB ?? {}), compact_messages: true } }))
    await profileBStarted
    expect(pref.saving.value).toBe(true)

    // Profile A's in-flight write rejects and its queued write cancels.
    rejectOldWrite(new Error('profile A write failed'))
    const pA1Result = await pA1Outcome
    const pA2Result = await pA2Outcome
    expect(pA1Result.ok).toBe(false)
    if (!pA1Result.ok) expect(String(pA1Result.err)).toContain('profile A write failed')
    expect(pA2Result.ok).toBe(false)
    if (!pA2Result.ok) expect(String(pA2Result.err)).toMatch(/profile locked/i)
    expect(queuedUpdater).not.toHaveBeenCalled()

    // Profile B's saving indicator must stay true until Profile B's own write completes.
    expect(pref.saving.value).toBe(true)
    expect(pref.value.value).toEqual({ roomB: { pinned: true } })

    releaseProfileBWrite()
    await pB

    expect(pref.saving.value).toBe(false)
    expect(pref.value.value).toEqual({ roomB: { pinned: true, compact_messages: true } })
    expect(storeState.setCalls.filter((c) => c.generation === profileAGen)).toHaveLength(1)
  })
})
