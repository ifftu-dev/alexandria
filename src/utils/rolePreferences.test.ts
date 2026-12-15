import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'

const storeState = vi.hoisted(() => ({
  entries: new Map<string, SettingEntry>(),
  setCalls: [] as Array<{ key: string; value: unknown }>,
  resetCalls: [] as string[],
}))

vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: vi.fn(),
}))

vi.mock('@/composables/useSettings', () => {
  const mapRef = ref(new Map<string, SettingEntry>())
  const syncMap = () => {
    mapRef.value = new Map(storeState.entries)
  }
  return {
    useSettings: () => ({
      byKey: computed(() => {
        syncMap()
        return mapRef.value
      }),
    }),
    useSetting: <T>(key: string) => {
      const local = computed<T | null>(() => {
        syncMap()
        const entry = mapRef.value.get(key)
        if (!entry) return null
        if (entry.kind === 'bool') return (entry.current_value === 'true') as T
        if (entry.kind === 'json') return JSON.parse(entry.current_value) as T
        return entry.current_value as T
      })
      return {
        get value() { return local.value },
        ref: local,
        set: async (next: T) => {
          storeState.setCalls.push({ key, value: next })
          const existing = storeState.entries.get(key)
          if (existing) {
            const encoded = existing.kind === 'json' ? JSON.stringify(next) : String(next)
            storeState.entries.set(key, { ...existing, current_value: encoded, is_default: false })
            syncMap()
          }
        },
        reset: async () => {
          storeState.resetCalls.push(key)
          const existing = storeState.entries.get(key)
          if (existing) {
            storeState.entries.set(key, { ...existing, current_value: existing.default_value, is_default: true })
            syncMap()
          }
        },
      }
    },
  }
})

import {
  ROLE_PREFERENCE_KEYS,
  STANDALONE_NEW_SETTING_KEYS,
  clearUnregisteredRolePreferenceFallback,
  normalizeChildViewOverrides,
  normalizeClassroomOverrides,
  normalizeEnum,
  useRolePreference,
} from './rolePreferences'

beforeEach(() => {
  storeState.entries.clear()
  storeState.setCalls = []
  storeState.resetCalls = []
  clearUnregisteredRolePreferenceFallback()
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
    storeState.entries.set('guardian.start_screen', {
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
    expect(pref.value.value).toBe('notebooks')
    expect(pref.provenance.value).toBe('inherited_default')
    expect(pref.isOverride.value).toBe(false)

    await pref.set('planner')
    expect(storeState.setCalls).toEqual([{ key: 'guardian.start_screen', value: 'planner' }])
    expect(pref.value.value).toBe('planner')
    expect(pref.provenance.value).toBe('custom_override')
    expect(pref.isOverride.value).toBe(true)

    await pref.reset()
    expect(storeState.resetCalls).toEqual(['guardian.start_screen'])
    expect(pref.value.value).toBe('notebooks')
    expect(pref.provenance.value).toBe('inherited_default')
  })

  it('reports unregistered standalone keys honestly and supports session override + reset', async () => {
    const pref = useRolePreference(ROLE_PREFERENCE_KEYS.INSTRUCTOR_DASHBOARD_DENSITY)
    expect(pref.isRegistered.value).toBe(false)
    expect(pref.value.value).toBe('comfortable')
    expect(pref.provenance.value).toBe('inherited_default')

    await pref.set('compact')
    expect(storeState.setCalls).toEqual([])
    expect(pref.value.value).toBe('compact')
    expect(pref.provenance.value).toBe('custom_override')

    await pref.reset()
    expect(pref.value.value).toBe('comfortable')
    expect(pref.provenance.value).toBe('inherited_default')
  })
})
