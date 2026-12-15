import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import type { CredentialShare, VerifiableCredential } from '@/types'
import ShareCredentialModal from './ShareCredentialModal.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  session: 'session-1' as string | null,
  settings: {} as Record<string, Ref<unknown>>,
  clipboardWrite: vi.fn<(text: string) => Promise<void>>(),
  download: vi.fn<(name: string, text: string) => void>(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => mocks.session,
}))
vi.mock('@/composables/useDisplayNames', () => ({
  useDisplayNames: () => ({
    displayName: (did: string) => did,
    ensureNames: vi.fn(async () => undefined),
  }),
}))
vi.mock('@/composables/useSettings', () => ({
  useSetting: (key: string) => {
    const cell = mocks.settings[key] ?? (mocks.settings[key] = ref(null))
    return { ref: cell, set: vi.fn(async (v: unknown) => { cell.value = v }) }
  },
}))
vi.mock('@/utils/downloadFile', () => ({
  downloadTextFile: (name: string, text: string) => mocks.download(name, text),
}))

const CREDENTIAL: VerifiableCredential = {
  '@context': ['https://www.w3.org/ns/credentials/v2'],
  id: 'urn:uuid:cred-1',
  type: ['VerifiableCredential', 'FormalCredential'],
  issuer: 'did:peer:4zQmissuer',
  validFrom: '2026-11-01T00:00:00Z',
  credentialSubject: { id: 'did:peer:4zQmlearner', skillId: 'rust', level: 4, score: 0.9 },
  proof: [
    {
      type: 'DataIntegrityProof',
      cryptosuite: 'eddsa-jcs-2022',
      created: '2026-12-01T10:00:00Z',
      verificationMethod: 'did:peer:4zQmissuer#k',
      proofPurpose: 'assertionMethod',
      proofValue: 'z123',
    },
  ],
}

function sharePayload(link: string | null = 'https://verify.example/#v1.abc'): CredentialShare {
  return {
    share_file: '{"format_version":"alexandria-credential-bundle/2.0"}',
    link,
    link_withheld: link ? null : { reason: 'no_verify_page' },
    preview: {
      result: {
        credentialId: 'urn:uuid:cred-1',
        validSignature: true,
        issuerResolved: true,
        revoked: false,
        statusValid: true,
        expired: false,
        subjectBound: true,
        integrityAnchored: false,
        suspended: false,
        superseded: false,
        verificationTime: '2026-12-01T10:00:00Z',
        statusValidFrom: '2026-11-12T08:00:00Z',
        pendingReasons: [],
        attestation: { outcome: 'not_supplied' },
        verifiedAssuranceLevel: 'local',
        acceptanceDecision: 'accept',
        id: 'vr-1',
        session_id: 'sess-1',
        attempt_id: null,
        step: 'verify',
        policy: 'default',
        outcome: 'satisfied',
        reason: null,
        subject_ref: null,
        detail: {},
        commitment_hash: '00',
        recorded_at: '2026-12-01T10:00:00Z',
      },
      trust: {
        trust: {
          state: 'verified_issuer_signed',
          issuer: 'did:peer:4zQmissuer',
          attestation: { outcome: 'not_supplied' },
        },
        provenance: { kind: 'self_reported', attestation: { outcome: 'not_supplied' } },
        issuer: 'did:peer:4zQmissuer',
        organisation: null,
        suspension: { state: 'not_suspended' },
        coverage_statement: null,
      },
      issuer_status_missing: false,
    },
  }
}

function setMockSetting(key: string, value: unknown): void {
  const cell = mocks.settings[key]
  if (cell) cell.value = value
  else mocks.settings[key] = ref(value)
}

const render = () =>
  mount(ShareCredentialModal, {
    props: {
      open: true,
      credentials: [CREDENTIAL],
      preselectedId: 'urn:uuid:cred-1',
    },
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { teleport: true },
    },
  })

beforeEach(() => {
  mocks.session = 'session-1'
  for (const key of Object.keys(mocks.settings)) delete mocks.settings[key]
  mocks.settings['privacy.credential_sharing_enabled'] = ref(true)
  mocks.settings['privacy.credential_share_links_enabled'] = ref(true)
  mocks.settings['privacy.credential_selective_only'] = ref(false)
  mocks.settings['privacy.credential_stopped_ids'] = ref([])
  mocks.clipboardWrite.mockReset().mockResolvedValue(undefined)
  mocks.download.mockReset()
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText: mocks.clipboardWrite },
  })
  mocks.invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === 'share_credential') {
      const linksAllowed = mocks.settings['privacy.credential_share_links_enabled']?.value === true
      return sharePayload(linksAllowed ? 'https://verify.example/#v1.abc' : null)
    }
    if (command === 'check_credential_disclosure') return undefined
    if (command === 'record_credential_disclosure') {
      return [
        {
          id: 'evt-1',
          credential_id: 'urn:uuid:cred-1',
          kind: 'share_link_copied',
          audience: null,
          revealed_fields: [],
          shared_at: '2026-12-01T10:00:00Z',
        },
      ]
    }
    return undefined
  })
})

describe('ShareCredentialModal', () => {
  it('rechecks and invalidates preview when sharing policy tightens while preview is open', async () => {
    const wrapper = render()
    await flushPromises()

    expect(wrapper.find('[data-testid=share-copy-link-button]').exists()).toBe(true)
    expect(mocks.invoke).not.toHaveBeenCalledWith('record_credential_disclosure', expect.anything())

    // Turning off share links re-prepares preview without a link.
    setMockSetting('privacy.credential_share_links_enabled', false)
    await flushPromises()
    expect(wrapper.find('[data-testid=share-copy-link-button]').exists()).toBe(false)
    expect(wrapper.find('[data-testid=share-save-file-button]').exists()).toBe(true)

    // Pausing sharing invalidates the prepared preview and shows the paused warning.
    setMockSetting('privacy.credential_sharing_enabled', false)
    await flushPromises()
    expect(wrapper.find('[data-testid=share-preview-paused]').exists()).toBe(true)
    expect(wrapper.find('[data-testid=share-save-file-button]').exists()).toBe(false)
  })

  it('surfaces an honest warning when copy succeeds but disclosure history recording fails', async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'share_credential') return sharePayload('https://verify.example/#v1.abc')
      if (command === 'check_credential_disclosure') return undefined
      if (command === 'record_credential_disclosure') throw new Error('history corrupt')
      return undefined
    })

    const wrapper = render()
    await flushPromises()

    await wrapper.find('[data-testid=share-copy-link-button]').trigger('click')
    await flushPromises()

    expect(mocks.clipboardWrite).toHaveBeenCalledWith('https://verify.example/#v1.abc')
    expect(wrapper.find('[data-testid=share-audit-error]').text()).toBe(
      en.credentials.disclosure.auditFailed,
    )
  })

  it('only claims download initiation after starting a file download', async () => {
    const wrapper = render()
    await flushPromises()

    const saveBtn = wrapper.find('[data-testid=share-save-file-button]')
    expect(saveBtn.text()).toBe(en.credentials.share.saveFile)
    await saveBtn.trigger('click')
    await flushPromises()

    expect(mocks.download).toHaveBeenCalledTimes(1)
    expect(saveBtn.text()).toBe(en.credentials.share.downloadInitiated)
  })
})
