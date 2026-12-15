import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref, type Ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import {
  DEFAULT_LEARNING_PERSONALIZATION,
  LEARNING_PERSONALIZATION_DEFINITIONS,
  LEARNING_SETTING_KEYS,
} from '@/composables/learningPersonalizationRegistry'

const state = vi.hoisted(() => ({
  activeProfileId: null as string | null,
  profileRef: null as Ref<string | null> | null,
  registryEntries: null as Ref<SettingEntry[]> | null,
  setCalls: [] as Array<{ key: string; value: unknown }>,
  resetCalls: [] as string[],
}))

vi.mock('@/composables/useProfiles', () => {
  state.profileRef = ref<string | null>(null)
  return {
    useProfiles: () => ({
      activeProfileId: state.profileRef!,
      activeProfile: computed(() => (state.profileRef!.value ? { id: state.profileRef!.value } : null)),
    }),
  }
})

vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => state.profileRef?.value ?? null,
}))

vi.mock('@/composables/useSettings', () => {
  state.registryEntries = ref<SettingEntry[]>([])
  const byKey = computed(() => {
    const map = new Map<string, SettingEntry>()
    for (const entry of state.registryEntries!.value) map.set(entry.key, entry)
    return map
  })

  return {
    useSettings: () => ({
      entries: state.registryEntries!,
      byKey,
    }),
    useSetting: <T,>(key: string) => {
      const local = computed<T | null>(() => {
        const entry = byKey.value.get(key)
        if (!entry) return null
        if (entry.kind === 'bool') return (entry.current_value === 'true') as T
        if (entry.kind === 'int') return Number.parseInt(entry.current_value, 10) as T
        if (entry.kind === 'json') return JSON.parse(entry.current_value) as T
        return entry.current_value as T
      })
      return {
        get value() {
          return local.value
        },
        ref: local,
        set: async (value: T) => {
          state.setCalls.push({ key, value })
          const entry = state.registryEntries!.value.find(item => item.key === key)
          if (entry) {
            entry.current_value = entry.kind === 'json' ? JSON.stringify(value) : String(value)
            entry.is_default = false
          }
        },
        reset: async () => {
          state.resetCalls.push(key)
          const entry = state.registryEntries!.value.find(item => item.key === key)
          if (entry) {
            entry.current_value = entry.default_value
            entry.is_default = true
          }
        },
      }
    },
  }
})

import {
  clearLearningPersonalizationCache,
  resetLearningPersonalizationHandles,
  useLearningPersonalization,
} from '@/composables/useLearningPersonalization'

describe('useLearningPersonalization', () => {
  beforeEach(() => {
    window.localStorage.clear()
    state.setCalls = []
    state.resetCalls = []
    state.registryEntries!.value = []
    state.profileRef!.value = 'profile-a'
    resetLearningPersonalizationHandles()
  })

  afterEach(() => {
    clearLearningPersonalizationCache()
    window.localStorage.clear()
  })

  it('defines standalone registry entries for every declared learning personalization key', () => {
    const declaredKeys = Object.values(LEARNING_SETTING_KEYS).sort()
    const definedKeys = LEARNING_PERSONALIZATION_DEFINITIONS.map(def => def.key).sort()
    expect(definedKeys).toEqual(declaredKeys)
  })

  it('isolates fallback preferences per profile and resets cleanly', async () => {
    const prefs = useLearningPersonalization()

    expect(prefs.readerFontScale.value).toBe(DEFAULT_LEARNING_PERSONALIZATION.readerFontScale)
    expect(prefs.plannerDailyGoalMinutes.value).toBe(30)

    await prefs.setReaderFontScale('large')
    await prefs.setFocusMode(true)
    await prefs.setPlannerDailyGoalMinutes(60)
    await prefs.setRevisionCadence('weekly')
    await prefs.setAnalyticsWindowDays(90)

    expect(prefs.readerFontScale.value).toBe('large')
    expect(prefs.focusMode.value).toBe(true)
    expect(prefs.plannerDailyGoalMinutes.value).toBe(60)
    expect(prefs.revisionCadence.value).toBe('weekly')
    expect(prefs.analyticsWindowDays.value).toBe(90)

    // Switch to another profile: defaults must apply, no bleed from profile-a
    state.profileRef!.value = 'profile-b'
    expect(prefs.readerFontScale.value).toBe('default')
    expect(prefs.focusMode.value).toBe(false)
    expect(prefs.plannerDailyGoalMinutes.value).toBe(30)
    expect(prefs.revisionCadence.value).toBe('daily')
    expect(prefs.analyticsWindowDays.value).toBe(30)

    // Switch back to profile-a: persisted values return
    state.profileRef!.value = 'profile-a'
    expect(prefs.readerFontScale.value).toBe('large')
    expect(prefs.focusMode.value).toBe(true)
    expect(prefs.plannerDailyGoalMinutes.value).toBe(60)

    // Reset reading/focus only: planner & analytics stay modified
    await prefs.resetReadingFocus()
    expect(prefs.readerFontScale.value).toBe('default')
    expect(prefs.focusMode.value).toBe(false)
    expect(prefs.plannerDailyGoalMinutes.value).toBe(60)
    expect(prefs.analyticsWindowDays.value).toBe(90)

    // Reset all restores everything
    await prefs.resetAll()
    expect(prefs.plannerDailyGoalMinutes.value).toBe(30)
    expect(prefs.revisionCadence.value).toBe('daily')
    expect(prefs.analyticsWindowDays.value).toBe(30)
  })

  it('delegates reads, writes, and resets to useSetting when keys exist in the backend registry', async () => {
    state.registryEntries!.value = [
      {
        key: LEARNING_SETTING_KEYS.READER_FONT_SCALE,
        scope: 'sync',
        category: 'Learning',
        label: 'Reader text size',
        description: 'Text size',
        kind: 'string',
        default_value: 'default',
        current_value: 'xlarge',
        is_default: false,
      },
      {
        key: LEARNING_SETTING_KEYS.FOCUS_MODE,
        scope: 'device',
        category: 'Learning',
        label: 'Focus mode',
        description: 'Focus mode',
        kind: 'bool',
        default_value: 'false',
        current_value: 'false',
        is_default: true,
      },
    ]

    const prefs = useLearningPersonalization()
    expect(prefs.readerFontScale.value).toBe('xlarge')

    await prefs.setFocusMode(true)
    expect(state.setCalls).toContainEqual({ key: LEARNING_SETTING_KEYS.FOCUS_MODE, value: true })
    expect(prefs.focusMode.value).toBe(true)

    await prefs.resetReadingFocus()
    expect(state.resetCalls).toContain(LEARNING_SETTING_KEYS.READER_FONT_SCALE)
    expect(state.resetCalls).toContain(LEARNING_SETTING_KEYS.FOCUS_MODE)
    expect(prefs.readerFontScale.value).toBe('default')
    expect(prefs.focusMode.value).toBe(false)
  })

  it('narrows unknown backend values safely to defaults', () => {
    state.registryEntries!.value = [
      {
        key: LEARNING_SETTING_KEYS.READER_FONT_SCALE,
        scope: 'sync',
        category: 'Learning',
        label: 'Reader text size',
        description: 'Text size',
        kind: 'string',
        default_value: 'default',
        current_value: 'gigantic-invalid',
        is_default: false,
      },
    ]

    const prefs = useLearningPersonalization()
    expect(prefs.readerFontScale.value).toBe('default')
  })
})
