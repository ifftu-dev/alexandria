import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { computed, ref } from 'vue'
import ReaderFocusControls from './ReaderFocusControls.vue'
import {
  clearLearningPersonalizationCache,
  resetLearningPersonalizationHandles,
  useLearningPersonalization,
} from '@/composables/useLearningPersonalization'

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
vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({ entries: ref([]), byKey: computed(() => new Map()) }),
  useSetting: () => ({ value: null, ref: ref(null), set: vi.fn(), reset: vi.fn() }),
}))

describe('ReaderFocusControls', () => {
  beforeEach(() => {
    window.localStorage.clear()
    resetLearningPersonalizationHandles()
  })

  afterEach(() => {
    clearLearningPersonalizationCache()
    window.localStorage.clear()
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

    // Switch to Focus tab and toggle Focus mode
    const focusTab = wrapper.findAll('[role="tab"]').find(b => b.text() === 'learn.personalization.tabFocus')
    await focusTab!.trigger('click')

    const switches = wrapper.findAll('[role="switch"]')
    expect(switches.length).toBe(3)
    await switches[0]!.trigger('click')
    expect(prefs.focusMode.value).toBe(true)

    // Reset defaults
    await wrapper.get('[data-reset-reading-focus]').trigger('click')
    expect(prefs.readerFontScale.value).toBe('default')
    expect(prefs.focusMode.value).toBe(false)
  })
})
