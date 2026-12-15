import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import AssistantAccessPanel from './AssistantAccessPanel.vue'

const store = vi.hoisted(() => ({
  values: {} as Record<string, Ref<unknown>>,
  setters: {} as Record<string, ReturnType<typeof vi.fn>>,
  invoke: vi.fn(),
}))

vi.mock('@/composables/profileSession', () => ({ getProfileSessionToken: () => 'session-1' }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: store.invoke }) }))
vi.mock('@/composables/useSettings', () => ({
  useSetting: (key: string) => {
    const cell = store.values[key] ?? (store.values[key] = ref(null))
    const setter =
      store.setters[key] ??
      (store.setters[key] = vi.fn(async (v: unknown) => {
        cell.value = v
      }))
    return { ref: cell, set: setter }
  },
}))

const render = () =>
  mount(AssistantAccessPanel, {
    global: { plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] },
  })

beforeEach(() => {
  for (const key of Object.keys(store.values)) delete store.values[key]
  for (const key of Object.keys(store.setters)) delete store.setters[key]
  store.invoke.mockReset()
  store.invoke.mockResolvedValue({ available: true, grants: [], activity: {} })
})

describe('AssistantAccessPanel AI & memory controls', () => {
  it('toggles local-only mode with explicit no-remote-fallback notice', async () => {
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid=local-only-active]').exists()).toBe(false)

    await wrapper.find('[data-testid=switch-ai-local-only]').trigger('click')
    await flushPromises()

    expect(store.setters['ai.local_only']).toHaveBeenCalledWith(true)
    expect(wrapper.find('[data-testid=local-only-active]').text()).toBe(en.chat.controls.localOnlyActiveNote)
  })

  it('toggles explicit review before sending and automatic titles', async () => {
    const wrapper = render()
    await flushPromises()

    await wrapper.find('[data-testid=switch-review-before-send]').trigger('click')
    await wrapper.find('[data-testid=switch-auto-titles]').trigger('click')
    await flushPromises()

    expect(store.setters['chat.review_before_send']).toHaveBeenCalledWith(true)
    expect(store.setters['chat.auto_titles']).toHaveBeenCalledWith(false)
  })

  it('disables memory proposals when learning memory is turned off', async () => {
    const wrapper = render()
    await flushPromises()

    await wrapper.find('[data-testid=switch-memory-enabled]').trigger('click')
    await flushPromises()

    expect(store.setters['ai.memory_enabled']).toHaveBeenCalledWith(false)
    const proposalsSwitch = wrapper.find('[data-testid=switch-memory-proposals]')
    expect(proposalsSwitch.attributes('disabled')).toBeDefined()
    expect(wrapper.text()).toContain(en.chat.controls.memoryProposalsDisabledByMemory)
  })

  it('surfaces an accessible error when saving a control fails', async () => {
    const wrapper = render()
    await flushPromises()
    store.setters['ai.local_only']?.mockRejectedValueOnce(new Error('storage busy'))

    await wrapper.find('[data-testid=switch-ai-local-only]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid=ai-controls-error]').text()).toContain('storage busy')
  })
})
