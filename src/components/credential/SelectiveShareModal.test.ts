import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import type { PresentationEnvelope } from '@/types'
import SelectiveShareModal from './SelectiveShareModal.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  session: 'session-1' as string | null,
  settings: {} as Record<string, Ref<unknown>>,
  clipboardWrite: vi.fn<(text: string) => Promise<void>>(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => mocks.session,
}))
vi.mock('@/composables/useSettings', () => ({
  useSetting: (key: string) => {
    const cell = mocks.settings[key] ?? (mocks.settings[key] = ref(null))
    return { ref: cell, set: vi.fn(async (v: unknown) => { cell.value = v }) }
  },
}))

const ENVELOPE: PresentationEnvelope = {
  '@context': ['https://www.w3.org/ns/credentials/v2'],
  id: 'urn:uuid:vp-1',
  type: ['VerifiablePresentation'],
  holder: 'did:peer:4zQmlearner',
  verifiableCredential: [],
  proof: {
    type: 'DataIntegrityProof',
    cryptosuite: 'eddsa-jcs-2022',
    created: '2026-12-01T10:00:00Z',
    verificationMethod: 'did:peer:4zQmlearner#k',
    proofPurpose: 'authentication',
    proofValue: 'z123',
    domain: 'did:web:hirer.example',
    challenge: 'nonce-1',
  },
}

const render = () =>
  mount(SelectiveShareModal, {
    props: { open: true, credentialId: 'urn:uuid:cred-1' },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { teleport: true },
    },
  })

async function preparePresentation(wrapper: ReturnType<typeof render>) {
  const inputs = wrapper.findAll('input')
  await inputs[2]!.setValue('did:web:hirer.example')
  await wrapper.find('[data-testid=selective-share-create]').trigger('click')
  await flushPromises()
}

beforeEach(() => {
  mocks.session = 'session-1'
  for (const key of Object.keys(mocks.settings)) delete mocks.settings[key]
  mocks.settings['privacy.credential_sharing_enabled'] = ref(true)
  mocks.settings['privacy.credential_stopped_ids'] = ref([])
  mocks.clipboardWrite.mockReset().mockResolvedValue(undefined)
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText: mocks.clipboardWrite },
  })
  mocks.invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === 'create_presentation') return ENVELOPE
    if (command === 'check_credential_disclosure') return undefined
    if (command === 'record_credential_disclosure') {
      return [
        {
          id: 'evt-sel-1',
          credential_id: 'urn:uuid:cred-1',
          kind: 'selective_presentation_copied',
          audience: 'did:web:hirer.example',
          revealed_fields: ['credentialSubject.level'],
          shared_at: '2026-12-01T10:00:00Z',
        },
      ]
    }
    return undefined
  })
})

describe('SelectiveShareModal', () => {
  it('does not record disclosure on preparation and records selective_presentation_copied after copy succeeds', async () => {
    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    expect(mocks.invoke).toHaveBeenCalledWith('create_presentation', expect.anything())
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())

    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('check_credential_disclosure', {
      req: {
        credential_ids: ['urn:uuid:cred-1'],
        kind: 'selective_presentation_copied',
      },
    })
    expect(mocks.clipboardWrite).toHaveBeenCalledTimes(1)
    expect(mocks.invoke).toHaveBeenCalledWith('record_credential_disclosure', {
      req: {
        credential_ids: ['urn:uuid:cred-1'],
        kind: 'selective_presentation_copied',
        audience: 'did:web:hirer.example',
        revealed_fields: ['credentialSubject.level'],
      },
    })
  })

  it('records nothing when clipboard copy fails', async () => {
    mocks.clipboardWrite.mockRejectedValue(new Error('clipboard unavailable'))
    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')
    await flushPromises()

    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
    expect(wrapper.find('[data-testid=selective-share-error]').text()).toContain('clipboard unavailable')
  })

  it('blocks copy when latest restrictions reject or profile session changes', async () => {
    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    mocks.session = 'session-2'
    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')
    await flushPromises()

    expect(mocks.clipboardWrite).not.toHaveBeenCalled()
    expect(mocks.invoke).not.toHaveBeenCalledWith('check_credential_disclosure', expect.anything())
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
    expect(wrapper.find('[data-testid=selective-share-error]').text()).toBe(
      en.credentials.disclosure.sessionChanged,
    )
  })

  it('disables copy when sharing is paused after preparation and surfaces audit failure honestly', async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'create_presentation') return ENVELOPE
      if (command === 'check_credential_disclosure') return undefined
      if (command === 'record_credential_disclosure') throw new Error('history write failed')
      return undefined
    })

    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    mocks.settings['privacy.credential_sharing_enabled'].value = false
    await flushPromises()
    expect(wrapper.find('[data-testid=selective-share-copy]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-testid=selective-share-paused]').exists()).toBe(true)

    mocks.settings['privacy.credential_sharing_enabled'].value = true
    await flushPromises()
    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')
    await flushPromises()

    expect(mocks.clipboardWrite).toHaveBeenCalledTimes(1)
    expect(wrapper.find('[data-testid=selective-share-audit-error]').text()).toContain('history write failed')
  })
})
