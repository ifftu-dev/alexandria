import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import RequestPolicy from './RequestPolicy.vue'
import OrganisationsSettings from './OrganisationsSettings.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  setSetting: vi.fn(),
  resetSetting: vi.fn(),
  enabled: 'false',
  isDefault: false,
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
vi.mock('@/composables/useSettings', () => {
  const value = ref('false')
  const isDefault = ref(false)
  return {
    useSettings: () => {
      value.value = mocks.enabled
      isDefault.value = mocks.isDefault
      return {
        byKey: computed(() =>
          new Map([
            [
              'organisations.enabled',
              {
                key: 'organisations.enabled',
                current_value: value.value,
                default_value: 'true',
                is_default: isDefault.value,
              },
            ],
          ]),
        ),
        ready: ref(true),
        initialize: async () => {},
        setSetting: async (key: string, next: string) => {
          await mocks.setSetting(key, next)
          value.value = next
          isDefault.value = false
        },
        resetSetting: async (key: string) => {
          await mocks.resetSetting(key)
          value.value = 'true'
          isDefault.value = true
        },
      }
    },
  }
})

const stubs = {
  OrgRequests: { template: '<div data-testid="org-requests" />' },
  OrgAccess: { props: ['cloudUrl'], template: '<div data-testid="org-access" />' },
  RecordDestinations: { props: ['showLog'], template: '<div data-testid="record-destinations" />' },
}

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.push.mockReset()
  mocks.setSetting.mockReset()
  mocks.resetSetting.mockReset()
  mocks.enabled = 'false'
  mocks.isDefault = false
})

describe('Track 14 provenance & policy boundaries', () => {
  it('marks authoritative assessment policies as required organisation rules', () => {
    const wrapper = mount(RequestPolicy, {
      props: {
        policy: { pass_mark: 0.85, min_trust_profile: 'camera' },
        org: 'Acme',
        device: { camera: true, support: null },
      },
    })
    expect(wrapper.find('[data-provenance="required_org_rule"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="request-policy-authoritative-note"]').text()).toBe(
      'organisations.requests.assessment.policy.authoritativeNote',
    )
  })

  it('distinguishes personal organisations preference from grants and supports reset to default', async () => {
    mocks.invoke.mockResolvedValue('https://cloud.example')
    const wrapper = mount(OrganisationsSettings, {
      props: { cloudSettingsSection: 'developer' },
      global: { stubs },
    })
    await flushPromises()

    const card = wrapper.get('[data-testid="organisations-preference-card"]')
    expect(card.find('[data-provenance="personal_preference"]').exists()).toBe(true)
    expect(card.find('[data-provenance="custom_override"]').exists()).toBe(true)

    await card.get('[data-provenance="custom_override"] button').trigger('click')
    await flushPromises()

    expect(mocks.resetSetting).toHaveBeenCalledWith('organisations.enabled')
    expect(card.find('[data-provenance="inherited_default"]').exists()).toBe(true)
  })
})
