import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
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
  failNextSet: false,
}))

const mockEntries = ref(new Map<string, SettingEntry>())
const mockReady = ref(true)
const mockLoading = ref(false)

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: vi.fn(),
  onProfileReady: vi.fn(),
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
vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({
    byKey: computed(() => mockEntries.value),
    ready: mockReady,
    loading: mockLoading,
  }),
  useSetting: <T>(key: string) => {
    const local = computed<T | null>(() => {
      const entry = mockEntries.value.get(key)
      if (!entry) return null
      if (entry.kind === 'bool') return (entry.current_value === 'true') as T
      return entry.current_value as T
    })
    return {
      get value() {
        return local.value
      },
      ref: local,
      set: async (next: T) => {
        if (mocks.failNextSet) {
          mocks.failNextSet = false
          throw new Error('guardian setting write failed')
        }
        const existing = mockEntries.value.get(key)
        if (existing) {
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: String(next), is_default: false })
          mockEntries.value = copy
        }
      },
      reset: async () => {
        const existing = mockEntries.value.get(key)
        if (existing) {
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: existing.default_value, is_default: true })
          mockEntries.value = copy
        }
      },
    }
  },
}))

function seedGuardianRegistry() {
  mockEntries.value = new Map<string, SettingEntry>([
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
        current_value: 'notebooks',
        is_default: true,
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
        current_value: 'false',
        is_default: true,
      },
    ],
  ])
}

function mountPanel() {
  return mount(GuardianPanel, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, settings, profile, common } } })],
      stubs: {
        ActivationTracker: true,
        NotebookCoverEditor: true,
        NotebookTransparency: true,
        RouterLink: { template: '<a><slot /></a>' },
      },
    },
  })
}

beforeEach(() => {
  seedGuardianRegistry()
  mockReady.value = true
  mockLoading.value = false
  mocks.failNextSet = false
  mocks.invoke.mockReset()
  mocks.invoke.mockImplementation(async (cmd: string) => (cmd === 'guardian_activation_list' ? [] : undefined))
  mocks.revokeLink.mockReset()
  mocks.isMinor = false
  mocks.isParent = true
  mocks.roles = ['learner', 'parent', 'instructor']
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

    expect(mockEntries.value.get('guardian.start_screen')?.current_value).toBe('planner')
    expect(mockEntries.value.get('guardian.high_contrast')?.current_value).toBe('true')
    expect(prefs.findAll('[data-provenance="custom_override"]').length).toBe(2)

    await wrapper.get('[data-testid="guardian-prefs-reset-all"]').trigger('click')
    await flushPromises()

    expect(mockEntries.value.get('guardian.start_screen')?.current_value).toBe('notebooks')
    expect(mockEntries.value.get('guardian.high_contrast')?.current_value).toBe('false')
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

  it('handles loading state and surfaces save errors honestly', async () => {
    mockReady.value = false
    mockLoading.value = true
    mockEntries.value = new Map()

    const wrapper = mountPanel()
    await flushPromises()
    expect(wrapper.find('[data-testid="guardian-prefs-loading"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="guardian-start-screen-select"]').attributes('disabled')).toBeDefined()

    seedGuardianRegistry()
    mockReady.value = true
    mockLoading.value = false
    await flushPromises()

    mocks.failNextSet = true
    await wrapper.get('[data-testid="guardian-start-screen-select"]').setValue('planner')
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('guardian setting write failed')
    expect(mockEntries.value.get('guardian.start_screen')?.current_value).toBe('notebooks')
  })
})
