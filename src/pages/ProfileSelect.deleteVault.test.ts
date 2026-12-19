import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createRouter, createMemoryHistory } from 'vue-router'
import { createI18n } from 'vue-i18n'

import en from '@/locales/en'
import ProfileSelect from './ProfileSelect.vue'

const invokeMock = vi.hoisted(() => vi.fn())

vi.mock('@/composables/useLocalApi', () => ({
  useLocalApi: () => ({ invoke: invokeMock }),
}))

vi.mock('@/composables/useBiometricVault', () => ({
  biometricSupported: vi.fn(async () => false),
  biometricCredentialExists: vi.fn(async () => false),
  getVaultPasswordViaBiometric: vi.fn(async () => null),
  clearBiometricVaultPassword: vi.fn(async () => undefined),
}))

describe('ProfileSelect auth-gated vault deletion', () => {
  beforeEach(() => {
    invokeMock.mockReset()
  })

  it('requires password verification before deleting a vault and routes to onboarding when last vault is removed', async () => {
    let profiles = [
      {
        id: 'prof-1',
        network_id: 'preprod',
        display_name: 'Aanya',
        avatar: { kind: 'folio', value: { seed: 'ax-0123456789abcdef' } },
        color: '#4f46e5',
        created_at: '2026-12-10T00:00:00Z',
        last_unlocked_at: null,
      },
    ]

    invokeMock.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'list_profiles') return [...profiles]
      if (command === 'get_active_profile_id') return null
      if (command === 'get_profile_cleanup_required') return false
      if (command === 'delete_profile') {
        if (args?.password !== 'correct-pass-123') {
          throw new Error('wrong password: decryption failed')
        }
        profiles = profiles.filter((p) => p.id !== args?.id)
        return null
      }
      return null
    })

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [
        { path: '/profiles', component: ProfileSelect },
        { path: '/onboarding', component: { template: '<div>Onboarding</div>' } },
      ],
    })
    await router.push('/profiles')
    await router.isReady()

    const i18n = createI18n({ legacy: false, locale: 'en', messages: { en } })
    const wrapper = mount(ProfileSelect, {
      global: {
        plugins: [i18n, router],
        stubs: {
          Teleport: true,
          Transition: false,
        },
      },
    })
    await flushPromises()

    // Select the profile card to reach the unlock screen
    const tile = wrapper.findAll('button').find((b) => b.text().includes('Aanya'))
    expect(tile).toBeTruthy()
    await tile!.trigger('click')
    await flushPromises()

    // Open delete vault modal
    const deleteTrigger = wrapper.findAll('button').find((b) => b.text().includes('Delete wallet'))
    expect(deleteTrigger).toBeTruthy()
    await deleteTrigger!.trigger('click')
    await flushPromises()

    // Attempt with wrong password — should show error and keep modal open
    const forms = wrapper.findAll('form')
    const modalForm = forms[forms.length - 1]!
    const modalInput = modalForm.find('input[type="password"]')
    await modalInput.setValue('wrong-pass')
    await modalForm.trigger('submit')
    await flushPromises()

    expect(invokeMock).toHaveBeenCalledWith('delete_profile', { id: 'prof-1', password: 'wrong-pass' })
    expect(wrapper.text()).toContain('Incorrect password or PIN')
    expect(profiles).toHaveLength(1)

    // Attempt with correct password — deletes vault and navigates to /onboarding
    await modalInput.setValue('correct-pass-123')
    await modalForm.trigger('submit')
    await flushPromises()

    expect(invokeMock).toHaveBeenCalledWith('delete_profile', { id: 'prof-1', password: 'correct-pass-123' })
    expect(profiles).toHaveLength(0)
    expect(router.currentRoute.value.path).toBe('/onboarding')
    wrapper.unmount()
  })
})
