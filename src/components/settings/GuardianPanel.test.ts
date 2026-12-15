import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import GuardianPanel from './GuardianPanel.vue'
import guardian from '@/locales/en/guardian.json'
import settings from '@/locales/en/settings.json'
import profile from '@/locales/en/profile.json'
import common from '@/locales/en/common.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  revokeLink: vi.fn(),
  isMinor: false,
  isParent: true,
  roles: ['learner', 'parent', 'instructor'] as string[],
  startScreen: 'notebooks',
  highContrast: false,
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: vi.fn(),
  useProfiles: () => ({ activeProfile: ref({ management_mode: 'self_managed' }) }),
}))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    isMinor: computed(() => mocks.isMinor),
    isParent: computed(() => mocks.isParent),
    roles: computed(() => mocks.roles),
  }),
}))
vi.mock('@/composables/useGuardian', () => ({
  useGuardian: () => ({
    guardians: ref([]),
    children: ref([]),
    revokeLink: mocks.revokeLink,
  }),
}))
vi.mock('@/composables/useSettings', () => {
  const startRef = ref('notebooks')
  const contrastRef = ref(false)
  const startDefault = ref(true)
  const contrastDefault = ref(true)
  return {
    useSettings: () => ({
      byKey: computed(() => {
        startRef.value = mocks.startScreen
        contrastRef.value = mocks.highContrast
        return new Map([
          [
            'guardian.start_screen',
            {
              key: 'guardian.start_screen',
              scope: 'sync',
              category: 'Guardian',
              label: '',
              description: '',
              kind: 'string',
              default_value: 'notebooks',
              current_value: startRef.value,
              is_default: startDefault.value,
            },
          ],
          [
            'guardian.high_contrast',
            {
              key: 'guardian.high_contrast',
              scope: 'device',
              category: 'Guardian',
              label: '',
              description: '',
              kind: 'bool',
              default_value: 'false',
              current_value: String(contrastRef.value),
              is_default: contrastDefault.value,
            },
          ],
        ])
      }),
    }),
    useSetting: (key: string) => {
      if (key === 'guardian.start_screen') {
        return {
          ref: startRef,
          set: async (next: string) => {
            mocks.startScreen = next
            startRef.value = next
            startDefault.value = false
          },
          reset: async () => {
            mocks.startScreen = 'notebooks'
            startRef.value = 'notebooks'
            startDefault.value = true
          },
        }
      }
      return {
        ref: contrastRef,
        set: async (next: boolean) => {
          mocks.highContrast = next
          contrastRef.value = next
          contrastDefault.value = false
        },
        reset: async () => {
          mocks.highContrast = false
          contrastRef.value = false
          contrastDefault.value = true
        },
      }
    },
  }
})

function mountPanel() {
  return mount(GuardianPanel, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, settings, profile, common } } })],
      stubs: {
        GuardianOffers: true,
        NotebookCoverEditor: true,
        NotebookTransparency: true,
        RouterLink: { template: '<a><slot /></a>' },
      },
    },
  })
}

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.revokeLink.mockReset()
  mocks.isMinor = false
  mocks.isParent = true
  mocks.roles = ['learner', 'parent', 'instructor']
  mocks.startScreen = 'notebooks'
  mocks.highContrast = false
})

describe('GuardianPanel', () => {
  it('shows guardian-scoped preferences for parent profiles with provenance, reset, and autonomy boundary', async () => {
    const wrapper = mountPanel()
    await flushPromises()

    const prefs = wrapper.get('[data-testid="guardian-viewing-preferences"]')
    expect(prefs.text()).toContain(guardian.preferences.multiRoleNote)
    expect(wrapper.get('[data-testid="guardian-autonomy-boundary"]').text()).toContain(guardian.preferences.autonomyBoundary)
    expect(wrapper.get('[data-testid="guardian-individual-approvals-note"]').text()).toContain(
      guardian.preferences.individualApprovalsBody,
    )

    await wrapper.get('[data-testid="guardian-start-screen-select"]').setValue('planner')
    await wrapper.get('[data-testid="guardian-high-contrast-switch"]').trigger('click')
    await flushPromises()

    expect(mocks.startScreen).toBe('planner')
    expect(mocks.highContrast).toBe(true)
    expect(prefs.findAll('[data-provenance="custom_override"]').length).toBe(2)

    await wrapper.get('[data-testid="guardian-prefs-reset-all"]').trigger('click')
    await flushPromises()

    expect(mocks.startScreen).toBe('notebooks')
    expect(mocks.highContrast).toBe(false)
    expect(prefs.findAll('[data-provenance="inherited_default"]').length).toBe(2)
  })

  it('hides parent viewing preferences for non-parent ward profiles while keeping individual approval notice', async () => {
    mocks.isParent = false
    mocks.isMinor = true
    mocks.roles = ['learner']

    const wrapper = mountPanel()
    await flushPromises()

    expect(wrapper.find('[data-testid="guardian-viewing-preferences"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="guardian-individual-approvals-note"]').exists()).toBe(true)
  })
})
