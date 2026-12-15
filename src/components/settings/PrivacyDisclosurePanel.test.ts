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
  it('defaults to private on missing/loading state and requires explicit opt-in', async () => {
    const wrapper = render()
    await flushPromises()

    // While settings are missing/null, profile publishing, bio, avatar, and public share links are all off.
    expect(wrapper.find('[data-testid=switch-profile-discoverable]').attributes('aria-checked')).toBe('false')
    expect(wrapper.find('[data-testid=switch-profile-show-bio]').attributes('aria-checked')).toBe('false')
    expect(wrapper.find('[data-testid=switch-profile-show-bio]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-testid=switch-profile-show-avatar]').attributes('aria-checked')).toBe('false')
    expect(wrapper.find('[data-testid=switch-profile-show-avatar]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-testid=switch-credential-share-links]').attributes('aria-checked')).toBe('false')

    // Explicit opt-in to discoverable enables bio/avatar controls while keeping them off until opted in.
    await wrapper.find('[data-testid=switch-profile-discoverable]').trigger('click')
    await flushPromises()
    expect(store.setters['privacy.profile_discoverable']).toHaveBeenCalledWith(true)
    expect(wrapper.find('[data-testid=switch-profile-show-bio]').attributes('disabled')).toBeUndefined()
    expect(wrapper.find('[data-testid=switch-profile-show-bio]').attributes('aria-checked')).toBe('false')

    await wrapper.find('[data-testid=switch-profile-show-bio]').trigger('click')
    await wrapper.find('[data-testid=switch-profile-show-avatar]').trigger('click')
    await wrapper.find('[data-testid=switch-credential-share-links]').trigger('click')
    await flushPromises()

    expect(store.setters['privacy.profile_show_bio']).toHaveBeenCalledWith(true)
    expect(store.setters['privacy.profile_show_avatar']).toHaveBeenCalledWith(true)
    expect(store.setters['privacy.credential_share_links_enabled']).toHaveBeenCalledWith(true)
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
    const confirmBtn = wrapper
      .findAll('button')
      .find((b) => b.text() === en.credentials.disclosure.stopAction && b.attributes('data-testid') !== 'stop-sharing-urn:uuid:cred-1')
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

  it('refuses stop/resume mutations and warns when stopped list or history is corrupt', async () => {
    const entries: DisclosureHistoryEntry[] = [
      {
        id: 'evt-1',
        credential_id: 'urn:uuid:cred-1',
        kind: 'share_file',
        audience: null,
        revealed_fields: [],
        shared_at: '2026-10-01T10:00:00Z',
      },
    ]
    store.values['privacy.credential_disclosure_history'] = ref(entries)
    store.values['privacy.credential_stopped_ids'] = ref({ corrupt: true })

    const wrapper = render()
    await flushPromises()

    await wrapper.find('[data-testid="stop-sharing-urn:uuid:cred-1"]').trigger('click')
    await flushPromises()
    const confirmBtn = wrapper
      .findAll('button')
      .find((b) => b.text() === en.credentials.disclosure.stopAction && b.attributes('data-testid') !== 'stop-sharing-urn:uuid:cred-1')
    await confirmBtn!.trigger('click')
    await flushPromises()

    expect(store.setters['privacy.credential_stopped_ids']).not.toHaveBeenCalled()
    expect(wrapper.find('[data-testid=privacy-disclosure-error]').exists()).toBe(true)

    // Corrupt disclosure history surfaces an error alert instead of claiming empty history.
    store.values['privacy.credential_disclosure_history'].value = { corrupt: true }
    await flushPromises()
    expect(wrapper.find('[data-testid=disclosure-history-corrupt]').exists()).toBe(true)
    expect(wrapper.find('[data-testid=disclosure-history-empty]').exists()).toBe(false)
  })

  it('labels confirmed delivery channels distinctly from legacy preparation records', async () => {
    const entries: DisclosureHistoryEntry[] = [
      {
        id: 'evt-link',
        credential_id: 'urn:uuid:cred-1',
        kind: 'share_link_copied',
        audience: null,
        revealed_fields: [],
        shared_at: '2026-10-01T10:00:00Z',
      },
      {
        id: 'evt-file',
        credential_id: 'urn:uuid:cred-1',
        kind: 'share_file_exported',
        audience: null,
        revealed_fields: [],
        shared_at: '2026-10-01T10:01:00Z',
      },
      {
        id: 'evt-sheet',
        credential_id: 'urn:uuid:cred-1',
        kind: 'share_sheet_handoff',
        audience: null,
        revealed_fields: [],
        shared_at: '2026-10-01T10:02:00Z',
      },
      {
        id: 'evt-selective',
        credential_id: 'urn:uuid:cred-1',
        kind: 'selective_presentation_copied',
        audience: 'did:web:verifier.example',
        revealed_fields: ['credentialSubject.level'],
        shared_at: '2026-10-01T10:03:00Z',
      },
      {
        id: 'evt-legacy-file',
        credential_id: 'urn:uuid:cred-1',
        kind: 'share_file',
        audience: null,
        revealed_fields: [],
        shared_at: '2026-09-01T10:00:00Z',
      },
      {
        id: 'evt-legacy-link',
        credential_id: 'urn:uuid:cred-1',
        kind: 'share_link',
        audience: null,
        revealed_fields: [],
        shared_at: '2026-09-01T10:01:00Z',
      },
      {
        id: 'evt-legacy-selective',
        credential_id: 'urn:uuid:cred-1',
        kind: 'selective_presentation',
        audience: 'did:web:old.example',
        revealed_fields: ['credentialSubject.level'],
        shared_at: '2026-09-01T10:02:00Z',
      },
    ]
    store.values['privacy.credential_disclosure_history'] = ref(entries)
    store.values['privacy.credential_stopped_ids'] = ref([])

    const wrapper = render()
    await flushPromises()

    expect(wrapper.find('[data-testid=disclosure-entry-evt-link]').text()).toContain(
      en.credentials.disclosure.kindShareLinkCopied,
    )
    expect(wrapper.find('[data-testid=disclosure-entry-evt-link]').text()).toContain('Recorded')
    expect(wrapper.find('[data-testid=disclosure-entry-evt-file]').text()).toContain(
      en.credentials.disclosure.kindShareFileExported,
    )
    expect(wrapper.find('[data-testid=disclosure-entry-evt-sheet]').text()).toContain(
      en.credentials.disclosure.kindShareSheetHandoff,
    )
    expect(wrapper.find('[data-testid=disclosure-entry-evt-selective]').text()).toContain(
      en.credentials.disclosure.kindSelectiveCopied,
    )

    expect(wrapper.find('[data-testid=disclosure-entry-evt-legacy-file]').text()).toContain(
      en.credentials.disclosure.kindShareFile,
    )
    expect(wrapper.find('[data-testid=disclosure-entry-evt-legacy-file]').text()).toContain('Prepared')
    expect(wrapper.find('[data-testid=disclosure-entry-evt-legacy-link]').text()).toContain(
      en.credentials.disclosure.kindShareLink,
    )
    expect(wrapper.find('[data-testid=disclosure-entry-evt-legacy-selective]').text()).toContain(
      en.credentials.disclosure.kindSelective,
    )
  })
})
