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

function setMockSetting(key: string, value: unknown): void {
  const cell = mocks.settings[key]
  if (cell) cell.value = value
  else mocks.settings[key] = ref(value)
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
    expect(wrapper.find('[data-testid=selective-share-error]').text()).toBe(
      en.credentials.disclosure.copyFailed,
    )
  })

  it('rejects absent profile session on preparation', async () => {
    mocks.session = null
    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    expect(mocks.invoke).not.toHaveBeenCalledWith('create_presentation', expect.anything())
    expect(wrapper.find('[data-testid=selective-share-error]').text()).toBe(
      en.credentials.disclosure.sessionRequired,
    )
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

    setMockSetting('privacy.credential_sharing_enabled', false)
    await flushPromises()
    expect(wrapper.find('[data-testid=selective-share-copy]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-testid=selective-share-paused]').exists()).toBe(true)

    setMockSetting('privacy.credential_sharing_enabled', true)
    await flushPromises()
    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')
    await flushPromises()

    expect(mocks.clipboardWrite).toHaveBeenCalledTimes(1)
    expect(wrapper.find('[data-testid=selective-share-audit-error]').text()).toBe(
      en.credentials.disclosure.auditFailed,
    )
  })

  it('does not resurrect a cancelled preparation when modal closes while create_presentation is pending', async () => {
    let resolveCreate!: (env: PresentationEnvelope) => void
    const pendingCreate = new Promise<PresentationEnvelope>((res) => {
      resolveCreate = res
    })
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'create_presentation') return pendingCreate
      return undefined
    })

    const wrapper = render()
    await flushPromises()
    const inputs = wrapper.findAll('input')
    await inputs[2]!.setValue('did:web:hirer.example')
    await wrapper.find('[data-testid=selective-share-create]').trigger('click')

    // Close modal before create_presentation resolves.
    await wrapper.setProps({ open: false })
    resolveCreate(ENVELOPE)
    await flushPromises()

    await wrapper.setProps({ open: true })
    await flushPromises()
    expect(wrapper.find('[data-testid=selective-share-copy]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=selective-share-create]').exists()).toBe(true)
  })

  it('does not copy a replacement envelope if check_credential_disclosure resolves after reopen', async () => {
    let resolveCheck!: () => void
    const pendingCheck = new Promise<void>((res) => {
      resolveCheck = res
    })
    let checkCount = 0
    const SECOND_ENVELOPE: PresentationEnvelope = { ...ENVELOPE, id: 'urn:uuid:vp-2' }
    let createCount = 0
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'create_presentation') {
        createCount += 1
        return createCount === 1 ? ENVELOPE : SECOND_ENVELOPE
      }
      if (command === 'check_credential_disclosure') {
        checkCount += 1
        return checkCount === 1 ? pendingCheck : undefined
      }
      return []
    })

    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    // Start first copy; check_credential_disclosure stays pending.
    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')

    // Close, reopen with a different credential, and prepare second envelope.
    await wrapper.setProps({ open: false })
    await wrapper.setProps({ open: true, credentialId: 'urn:uuid:cred-2' })
    await flushPromises()
    await preparePresentation(wrapper)

    // First check resolves late -> must NOT copy the second envelope or record anything.
    resolveCheck()
    await flushPromises()
    expect(mocks.clipboardWrite).not.toHaveBeenCalled()
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
  })

  it('does not attribute a pending clipboard copy to a replacement profile session or touch its UI', async () => {
    let resolveClipboard!: () => void
    const pendingClipboard = new Promise<void>((res) => {
      resolveClipboard = res
    })
    mocks.clipboardWrite.mockImplementationOnce(() => pendingClipboard)

    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')
    await vi.waitFor(() => expect(mocks.clipboardWrite).toHaveBeenCalledTimes(1))

    // Switch profile session and prepare a fresh presentation while session-1 clipboard is pending.
    mocks.session = 'session-2'
    await wrapper.setProps({ open: false })
    await wrapper.setProps({ open: true, credentialId: 'urn:uuid:cred-2' })
    await flushPromises()
    await preparePresentation(wrapper)

    // Session-1 clipboard finishes -> must NOT record under session-2 or disturb session-2 UI.
    resolveClipboard()
    await flushPromises()

    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())
    expect(wrapper.find('[data-testid=selective-share-audit-error]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=selective-share-copy]').exists()).toBe(true)
  })

  it('preserves recording with immutable metadata when modal closes in same session while clipboard is pending', async () => {
    let resolveClipboard!: () => void
    const pendingClipboard = new Promise<void>((res) => {
      resolveClipboard = res
    })
    mocks.clipboardWrite.mockImplementationOnce(() => pendingClipboard)

    const wrapper = render()
    await flushPromises()
    await preparePresentation(wrapper)

    await wrapper.find('[data-testid=selective-share-copy]').trigger('click')
    await vi.waitFor(() => expect(mocks.clipboardWrite).toHaveBeenCalledTimes(1))

    // Close modal in the same session before clipboard resolves.
    await wrapper.setProps({ open: false })
    resolveClipboard()
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('record_credential_disclosure', {
      req: {
        credential_ids: ['urn:uuid:cred-1'],
        kind: 'selective_presentation_copied',
        audience: 'did:web:hirer.example',
        revealed_fields: ['credentialSubject.level'],
      },
    })
  })
})
