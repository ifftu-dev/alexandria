import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import PrivacyDisclosurePanel, { type DisclosureHistoryEntry } from './PrivacyDisclosurePanel.vue'

const store = vi.hoisted(() => ({
  values: {} as Record<string, Ref<unknown>>,
  setters: {} as Record<string, ReturnType<typeof vi.fn>>,
}))

vi.mock('@/composables/profileSession', () => ({ getProfileSessionToken: () => 'session-1' }))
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
  mount(PrivacyDisclosurePanel, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { teleport: true },
    },
  })

beforeEach(() => {
  for (const key of Object.keys(store.values)) delete store.values[key]
  for (const key of Object.keys(store.setters)) delete store.setters[key]
})

describe('PrivacyDisclosurePanel', () => {
  it('controls profile discoverability, bio, and avatar visibility', async () => {
    const wrapper = render()
    await flushPromises()

    await wrapper.find('[data-testid=switch-profile-show-bio]').trigger('click')
    expect(store.setters['privacy.profile_show_bio']).toHaveBeenCalledWith(false)

    await wrapper.find('[data-testid=switch-profile-discoverable]').trigger('click')
    await flushPromises()
    expect(store.setters['privacy.profile_discoverable']).toHaveBeenCalledWith(false)
    expect(wrapper.find('[data-testid=switch-profile-show-bio]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-testid=switch-profile-show-avatar]').attributes('disabled')).toBeDefined()
  })

  it('pauses future credential sharing while displaying preservation notice', async () => {
    const wrapper = render()
    await flushPromises()

    expect(wrapper.find('[data-testid=sharing-paused-notice]').exists()).toBe(false)
    await wrapper.find('[data-testid=switch-credential-sharing]').trigger('click')
    await flushPromises()

    expect(store.setters['privacy.credential_sharing_enabled']).toHaveBeenCalledWith(false)
    expect(wrapper.find('[data-testid=sharing-paused-notice]').text()).toBe(en.credentials.disclosure.pausedNotice)
    expect(wrapper.find('[data-testid=switch-credential-share-links]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-testid=switch-credential-selective-only]').attributes('disabled')).toBeDefined()
  })

  it('renders disclosure history and stops/resumes future sharing without removing history', async () => {
    const entries: DisclosureHistoryEntry[] = [
      {
        id: 'evt-1',
        credential_id: 'urn:uuid:cred-1',
        kind: 'selective_presentation',
        audience: 'did:web:verifier.example',
        revealed_fields: ['credentialSubject.level'],
        shared_at: '2026-10-01T10:00:00Z',
      },
    ]
    store.values['privacy.credential_disclosure_history'] = ref(entries)
    store.values['privacy.credential_stopped_ids'] = ref([])

    const wrapper = render()
    await flushPromises()

    const row = wrapper.find('[data-testid=disclosure-entry-evt-1]')
    expect(row.exists()).toBe(true)
    expect(row.text()).toContain('urn:uuid:cred-1')
    expect(row.text()).toContain('did:web:verifier.example')
    expect(row.text()).toContain('credentialSubject.level')

    // Click Stop future sharing -> opens confirmation dialog -> confirm.
    await wrapper.find('[data-testid="stop-sharing-urn:uuid:cred-1"]').trigger('click')
    await flushPromises()
    const confirmBtn = wrapper.findAll('button').find((b) => b.text() === en.credentials.disclosure.stopAction && b.attributes('data-testid') !== 'stop-sharing-urn:uuid:cred-1')
    expect(confirmBtn).toBeDefined()
    await confirmBtn!.trigger('click')
    await flushPromises()

    expect(store.setters['privacy.credential_stopped_ids']).toHaveBeenCalledWith(['urn:uuid:cred-1'])
    // Existing disclosure record is preserved!
    expect(wrapper.find('[data-testid=disclosure-entry-evt-1]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="stopped-credential-urn:uuid:cred-1"]').exists()).toBe(true)

    // Resume future sharing.
    await wrapper.find('[data-testid="resume-sharing-urn:uuid:cred-1"]').trigger('click')
    await flushPromises()
    expect(store.setters['privacy.credential_stopped_ids']).toHaveBeenCalledWith([])
  })
})
