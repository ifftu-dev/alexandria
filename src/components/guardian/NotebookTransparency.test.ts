import { ref } from 'vue'
import { mount, flushPromises } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import NotebookTransparency from './NotebookTransparency.vue'

const api = vi.hoisted(() => ({ pause: vi.fn(), preview: vi.fn() }))
const profile = ref({ management_mode: 'adult_managed', unlock_mode: 'adult_assisted' })
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ activeProfile: profile }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key, locale: ref('en') }) }))
vi.mock('@/composables/useGuardian', () => ({ useGuardian: () => ({
  guardians: ref([{ id: 'a', status: 'active', peer_display_name: 'Fern' }]), refreshLinks: vi.fn(),
  previewPauseLink: api.preview, pauseLink: api.pause,
}) }))

it('reads the visible disclosure aloud and previews exactly one neutral pause notice before confirmation', async () => {
  const speak = vi.fn()
  vi.stubGlobal('SpeechSynthesisUtterance', class { text: string; constructor(text: string) { this.text = text } })
  vi.stubGlobal('speechSynthesis', { getVoices: () => [{ localService: true, lang: 'en' }], speak, cancel: vi.fn() })
  api.preview.mockResolvedValue({ link_id: 'a', recipient_name: 'Fern', notice_text: 'Future updates paused.', pending_discard_count: 2 })
  const wrapper = mount(NotebookTransparency, { global: { mocks: { $t: (key: string) => key } } })
  expect(wrapper.text()).toContain('learn.notebook.local')
  expect(wrapper.text()).not.toContain('learn.notebook.ownUnlock')
  await wrapper.get('[data-listen]').trigger('click')
  expect(speak.mock.calls[0]![0].text).toContain('Fern')
  await wrapper.get('[data-pause]').trigger('click')
  await flushPromises()
  expect(wrapper.text()).toContain('Future updates paused.')
  expect(api.pause).not.toHaveBeenCalled()
  await wrapper.get('textarea').setValue('Private fern')
  await wrapper.get('[data-confirm-pause]').trigger('click')
  expect(api.pause).toHaveBeenCalledExactlyOnceWith('a', 'Private fern')
  profile.value = { management_mode: 'self_managed', unlock_mode: 'password' }
  await flushPromises()
  expect(wrapper.text()).toContain('learn.notebook.ownUnlock')
  wrapper.unmount()
  vi.unstubAllGlobals()
})
