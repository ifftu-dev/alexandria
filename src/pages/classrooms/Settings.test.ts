import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import ClassroomSettings from './Settings.vue'
import classrooms from '@/locales/en/classrooms.json'
import common from '@/locales/en/common.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  leaveClassroom: vi.fn(),
  setDelayMs: 0,
  failNextSet: false,
}))

const mockEntries = ref(new Map<string, SettingEntry>())
const mockReady = ref(true)
const mockLoading = ref(false)

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { id: 'room-1' } }),
  useRouter: () => ({ push: mocks.push }),
}))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: vi.fn() }))
vi.mock('@/composables/useClassroom', () => ({
  useClassroom: () => ({
    currentClassroom: ref({
      id: 'room-1',
      name: 'Physics Lab',
      invite_code: 'INVITE-123',
      my_role: 'owner',
    }),
    members: ref([{ did: 'did:peer:4zQmAlice', display_name: 'Alice', role: 'owner' }]),
    removedClassroomId: ref(null),
    enterClassroom: async () => 1,
    exitClassroom: () => {},
    leaveClassroom: mocks.leaveClassroom,
    updateClassroom: async () => ({}),
    setMemberRole: async () => {},
    removeMember: async () => {},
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
      if (entry.kind === 'json') return JSON.parse(entry.current_value) as T
      return entry.current_value as T
    })
    return {
      get value() {
        return local.value
      },
      ref: local,
      set: async (next: T) => {
        if (mocks.setDelayMs > 0) {
          await new Promise((resolve) => setTimeout(resolve, mocks.setDelayMs))
        }
        if (mocks.failNextSet) {
          mocks.failNextSet = false
          throw new Error('save rejected')
        }
        const existing = mockEntries.value.get(key)
        if (existing) {
          const encoded = existing.kind === 'json' ? JSON.stringify(next) : String(next)
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: encoded, is_default: false })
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

function seedClassroomRegistry() {
  mockEntries.value = new Map<string, SettingEntry>([
    [
      'classrooms.default_channel_type',
      {
        key: 'classrooms.default_channel_type',
        scope: 'sync',
        category: 'Classrooms',
        label: '',
        description: '',
        kind: 'string',
        default_value: 'text',
        current_value: 'text',
        is_default: true,
      },
    ],
    [
      'classrooms.member_panel_default',
      {
        key: 'classrooms.member_panel_default',
        scope: 'device',
        category: 'Classrooms',
        label: '',
        description: '',
        kind: 'bool',
        default_value: 'true',
        current_value: 'true',
        is_default: true,
      },
    ],
    [
      'classrooms.classroom_overrides',
      {
        key: 'classrooms.classroom_overrides',
        scope: 'sync',
        category: 'Classrooms',
        label: '',
        description: '',
        kind: 'json',
        default_value: '{}',
        current_value: '{}',
        is_default: true,
      },
    ],
  ])
}

function mountSettings() {
  return mount(ClassroomSettings, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { classrooms, common } } })],
      stubs: { RouterLink: { template: '<a><slot /></a>' }, PersonSearch: true },
    },
  })
}

beforeEach(() => {
  seedClassroomRegistry()
  mockReady.value = true
  mockLoading.value = false
  mocks.setDelayMs = 0
  mocks.failNextSet = false
  mocks.invoke.mockReset()
  mocks.push.mockReset()
})

describe('Classroom Settings personal preferences', () => {
  it('preserves rapid concurrent per-classroom overrides without lost updates and resets cleanly', async () => {
    mocks.setDelayMs = 10
    const wrapper = mountSettings()
    await flushPromises()

    const section = wrapper.get('[data-testid="classroom-personal-preferences"]')
    expect(section.find('[data-provenance="personal_preference"]').exists()).toBe(true)
    expect(section.findAll('[data-provenance="inherited_default"]').length).toBe(4)

    // Fire three rapid edits concurrently before the first async write settles.
    await wrapper.get('[data-testid="classroom-pref-pin"]').trigger('click')
    await wrapper.get('[data-testid="classroom-pref-compact"]').trigger('click')
    await wrapper.get('[data-testid="classroom-pref-channel-type"]').setValue('announcement')

    await vi.waitFor(() => {
      const saved = JSON.parse(mockEntries.value.get('classrooms.classroom_overrides')!.current_value)
      expect(saved).toEqual({
        'room-1': { pinned: true, compact_messages: true, default_channel_type: 'announcement' },
      })
    })
    expect(section.findAll('[data-provenance="custom_override"]').length).toBe(3)
    expect(wrapper.find('[data-testid="classroom-reset-overrides"]').exists()).toBe(true)

    mocks.setDelayMs = 0
    await wrapper.get('[data-testid="classroom-reset-overrides"]').trigger('click')
    await flushPromises()

    expect(section.findAll('[data-provenance="custom_override"]').length).toBe(0)
    expect(wrapper.find('[data-testid="classroom-reset-overrides"]').exists()).toBe(false)
    expect(mocks.invoke).not.toHaveBeenCalled()
  })

  it('surfaces save errors honestly without leaving stale custom overrides', async () => {
    const wrapper = mountSettings()
    await flushPromises()

    mocks.failNextSet = true
    await wrapper.get('[data-testid="classroom-pref-pin"]').trigger('click')
    await flushPromises()

    expect(wrapper.get('[role="alert"]').text()).toContain('save rejected')
    expect(wrapper.findAll('[data-provenance="custom_override"]').length).toBe(0)
  })
})
