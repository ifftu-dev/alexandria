import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import { expect, it, vi } from 'vitest'
import en from '@/locales/en'
import ProfileHandover from './ProfileHandover.vue'
import NotebookAccessNotice from '@/components/profile/NotebookAccessNotice.vue'

const service = vi.hoisted(() => ({ preview: vi.fn(), finish: vi.fn(), replace: vi.fn(), pause: vi.fn() }))
const profile = ref({ management_mode: 'adult_managed', display_name: 'Robin' })
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({ activeProfile: profile, completeProfileHandover: service.finish }) }))
vi.mock('@/composables/useGuardian', () => ({ useGuardian: () => ({
  previewAssessmentDisclosure: service.preview, previewPauseLink: service.pause,
}) }))
vi.mock('vue-router', async () => ({ ...await vi.importActual<typeof import('vue-router')>('vue-router'), useRouter: () => ({ replace: service.replace }) }))
const global = {
  plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
  stubs: { RouterLink: { props: ['to'], template: '<a :href="to"><slot /></a>' } },
}

it('uses the notebook’s current recipients, offers help immediately and requires intentional link choices', async () => {
  service.preview.mockResolvedValue([
    { link_id: 'one', recipient_name: 'Ari', link_status: 'active', will_share: true, disclosure_scope: 'outcome_only' },
    { link_id: 'two', recipient_name: 'Bo', link_status: 'paused', will_share: false, disclosure_scope: 'none' },
  ])
  service.pause.mockResolvedValue({ pending_discard_count: 2, already_delivered_count: 1 })
  const w = mount(ProfileHandover, { global })
  await flushPromises()
  expect(w.find('a[href="/safety/help"]').exists()).toBe(true)
  await w.get('input[name="current"]').setValue('assisted password')
  await w.get('form').trigger('submit')
  expect(w.find('a[href="/safety/help"]').exists()).toBe(true)
  await w.get('button[data-answer="two"]').trigger('click')
  expect(w.get('[role="status"]').text()).toContain('Try again')
  await w.get('button[data-answer="one"]').trigger('click')
  await w.get('button[data-answer="private"]').trigger('click')
  await w.get('button[data-answer="pause"]').trigger('click')
  await w.get('input[value="age_appropriate_pin"]').setValue()
  await w.get('input[name="new"]').setValue('247139')
  await w.get('input[name="confirm"]').setValue('247139')
  expect(w.get('button[type="submit"]').attributes('disabled')).toBeDefined()
  await w.get('input[name="one"][value="pause"]').setValue()
  await w.get('input[name="two"][value="keep"]').setValue()
  await w.get('form').trigger('submit')
  expect(service.finish).toHaveBeenCalledWith('assisted password', 'age_appropriate_pin', '247139', [
    { link_id: 'one', previous_status: 'active', decision: 'pause' },
    { link_id: 'two', previous_status: 'paused', decision: 'keep' },
  ])
  expect(service.replace).toHaveBeenCalledWith('/profiles')
})

it('describes assisted local access and the personal unlock separately', async () => {
  const w = mount(NotebookAccessNotice, { global })
  expect(w.text()).toContain('adult who knows')
  profile.value.management_mode = 'self_managed'
  await flushPromises()
  expect(w.text()).toContain('notebook unlock')
  expect(w.text()).not.toMatch(/only you/i)
})

it('reads the current audience with a local voice and lets an unlinked learner practise by pointing', async () => {
  service.preview.mockResolvedValue([])
  const speak = vi.fn()
  vi.stubGlobal('speechSynthesis', { getVoices: () => [{ lang: 'en-IN', localService: true }], speak, cancel: vi.fn() })
  vi.stubGlobal('SpeechSynthesisUtterance', class {
    readonly text: string
    constructor(text: string) { this.text = text }
  })
  const w = mount(ProfileHandover, { global })
  try {
    await flushPromises()
    await w.get('input[name="current"]').setValue('assisted password')
    await w.get('form').trigger('submit')
    const listen = w.findAll('button').find(button => button.text() === en.profile.family.listen)
    expect(listen).toBeDefined()
    await listen?.trigger('click')
    expect(speak.mock.calls[0]?.[0].text).toContain('Nobody')
    expect(speak.mock.calls[0]?.[0].text).not.toContain('assisted password')
    const nobody = w.findAll('button').find(button => button.text() === 'Nobody')
    expect(nobody).toBeDefined()
    await nobody?.trigger('click')
    expect(w.get('[data-answer="private"]').isVisible()).toBe(true)
  } finally {
    w.unmount()
    vi.unstubAllGlobals()
  }
})
