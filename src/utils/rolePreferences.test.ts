import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'

const storeState = vi.hoisted(() => ({
  setCalls: [] as Array<{ key: string; value: unknown }>,
  resetCalls: [] as string[],
  setImpl: null as ((key: string, value: unknown) => Promise<void>) | null,
}))

const mockEntries = ref(new Map<string, SettingEntry>())
const mockReady = ref(true)
const mockLoading = ref(false)

vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: vi.fn(),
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
        storeState.setCalls.push({ key, value: next })
        if (storeState.setImpl) {
          await storeState.setImpl(key, next)
        }
        const existing = mockEntries.value.get(key)
        if (existing) {
          const encoded = existing.kind === 'json' ? JSON.stringify(next) : String(next)
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: encoded, is_default: false })
          mockEntries.value = copy
        }
      },
      reset: async () => {
        storeState.resetCalls.push(key)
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
    expect(storeState.setCalls).toEqual([{ key: 'guardian.start_screen', value: 'planner' }])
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
})
