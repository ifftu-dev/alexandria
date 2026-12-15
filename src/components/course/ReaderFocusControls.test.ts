import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { computed, ref, type Ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import { LEARNING_PERSONALIZATION_DEFINITIONS } from '@/composables/learningPersonalizationRegistry'

const state = vi.hoisted(() => ({
  registryEntries: null as Ref<SettingEntry[]> | null,
  failNextSet: null as Error | null,
}))

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/composables/useProfiles', () => {
  const activeProfileId = ref<string | null>('profile-reader')
  return {
    useProfiles: () => ({
      activeProfileId,
      activeProfile: computed(() => ({ id: activeProfileId.value })),
    }),
  }
})
vi.mock('@/composables/profileSession', () => ({ getProfileSessionToken: () => 'profile-reader' }))
vi.mock('@/composables/useSettings', () => {
  state.registryEntries = ref<SettingEntry[]>([])
  const byKey = computed(() => {
    const map = new Map<string, SettingEntry>()
    for (const entry of state.registryEntries!.value) map.set(entry.key, entry)
    return map
  })
  return {
    useSettings: () => ({ entries: state.registryEntries!, byKey }),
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
        get value() { return local.value },
        ref: local,
        set: async (value: T) => {
          if (state.failNextSet) {
            const err = state.failNextSet
            state.failNextSet = null
            throw err
          }
          const entry = state.registryEntries!.value.find(item => item.key === key)
          if (entry) {
            entry.current_value = entry.kind === 'json' ? JSON.stringify(value) : String(value)
            entry.is_default = false
          }
        },
        reset: async () => {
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

import ReaderFocusControls from './ReaderFocusControls.vue'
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

describe('ReaderFocusControls', () => {
  beforeEach(() => {
    state.failNextSet = null
    state.registryEntries!.value = buildAllEntries()
    resetLearningPersonalizationHandles()
  })

  afterEach(() => {
    resetLearningPersonalizationHandles()
  })

  it('updates reading typography, focus mode, and resets back to defaults', async () => {
    const wrapper = mount(ReaderFocusControls, {
      props: { isTextLesson: true, isAssessment: false },
      global: {
        mocks: { $t: (k: string) => k },
        stubs: {
          AppModal: {
            props: ['open', 'title'],
            template: '<div v-if="open" data-modal><slot /></div>',
          },
        },
      },
    })

    await wrapper.get('[data-reader-focus-trigger]').trigger('click')
    expect(wrapper.find('[data-modal]').exists()).toBe(true)

    const largeBtn = wrapper.findAll('button').find(b => b.text() === 'learn.personalization.scales.large')
    expect(largeBtn).toBeTruthy()
    await largeBtn!.trigger('click')

    const prefs = useLearningPersonalization()
    expect(prefs.readerFontScale.value).toBe('large')
    expect(prefs.readerCssVars.value['--reader-font-size']).toBe('1.125rem')

    const focusTab = wrapper.findAll('[role="tab"]').find(b => b.text() === 'learn.personalization.tabFocus')
    await focusTab!.trigger('click')

    const switches = wrapper.findAll('[role="switch"]')
    expect(switches.length).toBe(3)
    await switches[0]!.trigger('click')
    expect(prefs.focusMode.value).toBe(true)

    await wrapper.get('[data-reset-reading-focus]').trigger('click')
    await flushPromises()
    expect(prefs.readerFontScale.value).toBe('default')
    expect(prefs.focusMode.value).toBe(false)
  })

  it('shows unavailable notice and write failure alert when backend settings are unavailable or reject', async () => {
    state.registryEntries!.value = []
    const wrapper = mount(ReaderFocusControls, {
      props: { isTextLesson: true },
      global: {
        mocks: { $t: (k: string) => k },
        stubs: {
          AppModal: {
            props: ['open', 'title'],
            template: '<div v-if="open" data-modal><slot /></div>',
          },
        },
      },
    })

    await wrapper.get('[data-reader-focus-trigger]').trigger('click')
    expect(wrapper.find('[data-settings-unavailable]').exists()).toBe(true)

    const largeBtn = wrapper.findAll('button').find(b => b.text() === 'learn.personalization.scales.large')
    await largeBtn!.trigger('click')
    expect(wrapper.find('[data-settings-write-error]').exists()).toBe(true)
  })
})
