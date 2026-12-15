import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import ClassroomSettings from './Settings.vue'
import classrooms from '@/locales/en/classrooms.json'
import common from '@/locales/en/common.json'
import { clearUnregisteredRolePreferenceFallback } from '@/utils/rolePreferences'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  leaveClassroom: vi.fn(),
}))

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
    members: ref([{ stake_address: 'addr1', display_name: 'Alice', role: 'owner' }]),
    leaveClassroom: mocks.leaveClassroom,
  }),
}))
vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({ byKey: computed(() => new Map()) }),
  useSetting: () => ({
    value: null,
    ref: ref(null),
    set: vi.fn(),
    reset: vi.fn(),
  }),
}))

function mountSettings() {
  return mount(ClassroomSettings, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { classrooms, common } } })],
      stubs: { RouterLink: { template: '<a><slot /></a>' } },
    },
  })
}

beforeEach(() => {
  clearUnregisteredRolePreferenceFallback()
  mocks.invoke.mockReset()
  mocks.push.mockReset()
})

describe('Classroom Settings personal preferences', () => {
  it('separates per-classroom personal overrides from shared classroom settings and resets cleanly', async () => {
    const wrapper = mountSettings()
    await flushPromises()

    const section = wrapper.get('[data-testid="classroom-personal-preferences"]')
    expect(section.find('[data-provenance="personal_preference"]').exists()).toBe(true)
    expect(section.findAll('[data-provenance="inherited_default"]').length).toBe(4)

    // Pin classroom and change default channel type for this classroom.
    await wrapper.get('[data-testid="classroom-pref-pin"]').trigger('click')
    await wrapper.get('[data-testid="classroom-pref-channel-type"]').setValue('announcement')
    await flushPromises()

    expect(section.findAll('[data-provenance="custom_override"]').length).toBe(2)
    expect(wrapper.find('[data-testid="classroom-reset-overrides"]').exists()).toBe(true)

    // Reset all overrides for this classroom.
    await wrapper.get('[data-testid="classroom-reset-overrides"]').trigger('click')
    await flushPromises()

    expect(section.findAll('[data-provenance="custom_override"]').length).toBe(0)
    expect(wrapper.find('[data-testid="classroom-reset-overrides"]').exists()).toBe(false)
    // Never invokes shared classroom admin commands when changing personal prefs.
    expect(mocks.invoke).not.toHaveBeenCalled()
  })
})
