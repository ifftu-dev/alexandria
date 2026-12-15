import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref, type Ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import {
  DEFAULT_LEARNING_PERSONALIZATION,
  LEARNING_PERSONALIZATION_DEFINITIONS,
  LEARNING_SETTING_KEYS,
} from '@/composables/learningPersonalizationRegistry'

const state = vi.hoisted(() => ({
  profileRef: null as Ref<string | null> | null,
  registryEntries: null as Ref<SettingEntry[]> | null,
  setCalls: [] as Array<{ key: string; value: unknown }>,
  resetCalls: [] as string[],
  failNextSet: null as Error | null,
  failNextReset: null as Error | null,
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
          if (state.failNextSet) {
            const err = state.failNextSet
            state.failNextSet = null
            throw err
          }
          state.setCalls.push({ key, value })
          const entry = state.registryEntries!.value.find(item => item.key === key)
          if (entry) {
            entry.current_value = entry.kind === 'json' ? JSON.stringify(value) : String(value)
            entry.is_default = false
          }
        },
        reset: async () => {
          if (state.failNextReset) {
            const err = state.failNextReset
            state.failNextReset = null
            throw err
          }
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
  resetLearningPersonalizationHandles,
  useLearningPersonalization,
} from '@/composables/useLearningPersonalization'

function buildAllEntries(): SettingEntry[] {
  return LEARNING_PERSONALIZATION_DEFINITIONS.map(def => {
    const encoded = def.kind === 'json' ? JSON.stringify(def.defaultValue) : String(def.defaultValue)
    return {
      key: def.key,
      scope: def.scope,
      category: def.category,
      label: def.label,
      description: def.description,
      kind: def.kind,
      default_value: encoded,
      current_value: encoded,
      is_default: true,
    }
  })
}

describe('useLearningPersonalization', () => {
  beforeEach(() => {
    window.localStorage.clear()
    state.setCalls = []
    state.resetCalls = []
    state.failNextSet = null
    state.failNextReset = null
    state.registryEntries!.value = buildAllEntries()
    state.profileRef!.value = 'profile-a'
    resetLearningPersonalizationHandles()
  })

  afterEach(() => {
    resetLearningPersonalizationHandles()
    window.localStorage.clear()
  })

  it('defines standalone registry entries for every declared learning personalization key', () => {
    const declaredKeys = Object.values(LEARNING_SETTING_KEYS).sort()
    const definedKeys = LEARNING_PERSONALIZATION_DEFINITIONS.map(def => def.key).sort()
    expect(definedKeys).toEqual(declaredKeys)
  })

  it('delegates reads, writes, and resets to useSetting without writing localStorage', async () => {
    const setItemSpy = vi.spyOn(Storage.prototype, 'setItem')
    const prefs = useLearningPersonalization()

    expect(prefs.settingsUnavailable.value).toBe(false)
    expect(prefs.readerFontScale.value).toBe(DEFAULT_LEARNING_PERSONALIZATION.readerFontScale)

    expect(await prefs.setReaderFontScale('large')).toBe(true)
    expect(await prefs.setFocusMode(true)).toBe(true)
    expect(prefs.readerFontScale.value).toBe('large')
    expect(prefs.focusMode.value).toBe(true)
    expect(state.setCalls).toContainEqual({ key: LEARNING_SETTING_KEYS.READER_FONT_SCALE, value: 'large' })
    expect(state.setCalls).toContainEqual({ key: LEARNING_SETTING_KEYS.FOCUS_MODE, value: true })
    expect(setItemSpy).not.toHaveBeenCalled()

    expect(await prefs.resetReadingFocus()).toBe(true)
    expect(state.resetCalls).toContain(LEARNING_SETTING_KEYS.READER_FONT_SCALE)
    expect(state.resetCalls).toContain(LEARNING_SETTING_KEYS.FOCUS_MODE)
    expect(prefs.readerFontScale.value).toBe('default')
    expect(prefs.focusMode.value).toBe(false)
    setItemSpy.mockRestore()
  })

  it('handles unavailable settings cleanly without falling back to browser storage', async () => {
    state.registryEntries!.value = []
    const prefs = useLearningPersonalization()

    expect(prefs.settingsUnavailable.value).toBe(true)
    expect(prefs.readerFontScale.value).toBe('default')

    const wrote = await prefs.setReaderFontScale('large')
    expect(wrote).toBe(false)
    expect(prefs.writeError.value).toContain(LEARNING_SETTING_KEYS.READER_FONT_SCALE)
    expect(window.localStorage.length).toBe(0)

    const resetOk = await prefs.resetReadingFocus()
    expect(resetOk).toBe(false)
    expect(prefs.writeError.value).toContain('Setting unavailable')
  })

  it('surfaces failed writes and resets via writeError and clears on profile switch', async () => {
    const prefs = useLearningPersonalization()

    state.failNextSet = new Error('disk full')
    expect(await prefs.setFocusMode(true)).toBe(false)
    expect(prefs.writeError.value).toBe('disk full')

    prefs.clearWriteError()
    expect(prefs.writeError.value).toBeNull()

    state.failNextReset = new Error('profile locked')
    expect(await prefs.resetPlanner()).toBe(false)
    expect(prefs.writeError.value).toBe('profile locked')

    // Switching profile clears stale error state
    state.profileRef!.value = 'profile-b'
    await Promise.resolve()
    expect(prefs.writeError.value).toBeNull()
  })

  it('narrows unknown backend values safely to defaults', () => {
    const entry = state.registryEntries!.value.find(e => e.key === LEARNING_SETTING_KEYS.READER_FONT_SCALE)!
    entry.current_value = 'gigantic-invalid'

    const prefs = useLearningPersonalization()
    expect(prefs.readerFontScale.value).toBe('default')
  })
})
