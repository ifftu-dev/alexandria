import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import en from '@/locales/en'
import Onboarding from './Onboarding.vue'

const api = vi.hoisted(() => ({ invoke: vi.fn(), create: vi.fn(), restore: vi.fn(), replace: vi.fn(), persistLook: vi.fn(), biometric: vi.fn(), store: vi.fn() }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }))
vi.mock('vue-router', () => ({ useRoute: () => ({ query: {} }), useRouter: () => ({ replace: api.replace }) }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: api.invoke }) }))
const profiles = ref<{ id: string }[]>([])
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({
  profiles, activeProfileId: ref('one'), refreshProfiles: vi.fn(), createProfile: api.create, restoreProfileWithMnemonic: api.restore,
}), onProfileReady: () => () => {}, onProfileLocked: () => () => {} }))
vi.mock('@/composables/useBiometricVault', () => ({ biometricSupported: api.biometric, storeVaultPasswordForBiometric: api.store }))
vi.mock('@/composables/useLocale', () => ({ useLocale: () => ({ persistLocaleToProfile: vi.fn() }) }))
vi.mock('@/composables/useSettings', () => ({ useSetting: () => ({ ref: ref(null), set: api.persistLook }), useSettings: () => ({}) }))
vi.mock('@/components/onboarding/OnboardingGoalsStep.vue', () => ({ default: { name: 'OnboardingGoalsStep', emits: ['done'], template: '<button data-goals-done @click="$emit(\'done\')" />' } }))
vi.mock('@/composables/useApplications', () => ({ markRecoveryPhraseBackedUp: vi.fn() }))

let w: VueWrapper
const next = async () => { await w.get('[data-next]').trigger(w.find('form').exists() ? 'submit' : 'click'); await flushPromises() }
async function begin(mode: 'create' | 'restore') {
  w = mount(Onboarding, { attachTo: document.body, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    stubs: {
      OnboardingScene: true, Starfield: true, SkyMotto: true, LocaleDropdown: true, PersonhoodLabPanel: true, AppPreview: true, GuardianInvitePreview: true,
    },
  } })
  await flushPromises()
  await w.get(mode === 'create' ? '[data-next]' : '[data-restore]').trigger('click')
}
async function fillYou(username = 'asha_rao', year = '1994') {
  await w.get('.onb-name').setValue('Asha Rao')
  const [day, month, y] = w.findAll('.bd-input')
  await day!.setValue('08'); await month!.setValue('03'); await y!.setValue(year)
  await w.get('.onb-username').setValue(username)
}
async function fillPasswords() {
  for (const input of w.findAll('.onb-secret input')) await input.setValue('correct horse battery')
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.stubGlobal('matchMedia', () => ({ matches: false, addEventListener() {}, removeEventListener() {} }))
  for (const mock of Object.values(api)) mock.mockReset()
  profiles.value = []
  api.biometric.mockResolvedValue(false)
  api.persistLook.mockResolvedValue(undefined)
  api.invoke.mockResolvedValue({ available: true, authoritative: true })
  api.create.mockImplementation(async () => { profiles.value = [{ id: 'one' }]; return { mnemonic: 'orbit canyon velvet', summary: { id: 'one' } } })
  api.restore.mockImplementation(async () => { profiles.value = [{ id: 'one' }] })
})
afterEach(() => { w.unmount(); vi.useRealTimers(); vi.unstubAllGlobals() })

it('never makes a username from the name, and looks up only what was typed as one', async () => {
  await begin('create')
  await w.get('.onb-name').setValue('Asha Rao')
  await vi.advanceTimersByTimeAsync(1000)
  expect((w.get('.onb-username').element as HTMLInputElement).value).toBe('')
  expect(api.invoke).not.toHaveBeenCalled()
  expect(w.text()).toContain('This is how people find you')
  await fillYou('')
  await next()
  expect(w.text()).toContain(en.onboarding.errors.usernameInvalid)
  await w.get('.onb-username').setValue('asha_rao')
  await vi.advanceTimersByTimeAsync(500)
  expect(api.invoke.mock.calls).toEqual([['check_username_availability', { username: 'asha_rao' }]])
})

it('drops a slow reply for an earlier username and says when it could not check', async () => {
  await begin('create')
  let answer: (value: unknown) => void = () => {}
  api.invoke.mockReturnValueOnce(new Promise(resolve => { answer = resolve }))
  await fillYou('first_name')
  await vi.advanceTimersByTimeAsync(500)
  api.invoke.mockRejectedValueOnce(new Error('offline'))
  await w.get('.onb-username').setValue('second_name')
  await vi.advanceTimersByTimeAsync(500)
  answer({ available: false, authoritative: true })
  await flushPromises()
  expect(w.text()).toContain("Can't check availability right now")
  expect(w.text()).not.toContain('already taken')
})

it('lets somebody teach and guide a child, and keeps child linking inside setup', async () => {
  await begin('create')
  await fillYou()
  await w.get('[data-extra="instructor"]').trigger('click')
  await w.get('[data-extra="parent"]').trigger('click')
  await next()
  await next()
  expect(w.text()).toContain(en.onboarding.password.noRecoveryWarning)
  expect(w.text()).toContain('no automatic cloud backup')
  await fillPasswords()
  await next()
  expect(api.create.mock.calls[0]?.[4]).toEqual({ roles: ['learner', 'instructor', 'parent'], birthdate: '1994-03-08' })
  expect(w.text()).toContain('not your local files or learning history')
  await next()
  await w.get('[data-goals-done]').trigger('click')
  expect(w.text()).toContain(en.onboarding.linkChild.heading)
  expect(api.replace).not.toHaveBeenCalled()
  await w.get('[data-skip-link]').trigger('click')
  expect(api.replace).toHaveBeenCalledWith('/guardian')
})

it('restores past the look in one tap, without writing a look, and reports biometrics', async () => {
  api.biometric.mockResolvedValue(true)
  api.store.mockResolvedValue('secure')
  await begin('restore')
  await fillYou()
  await next()
  await w.get('[data-skip-look]').trigger('click')
  expect(w.text()).toContain('12, 15, or 24 words')
  await w.get('.onb-phrase').setValue(Array.from({ length: 12 }, () => 'orbit').join(' '))
  await fillPasswords()
  await w.get('[role="switch"]').trigger('click')
  await next()
  expect(api.restore).toHaveBeenCalledOnce()
  expect(api.persistLook).not.toHaveBeenCalled()
  expect(w.get('[data-biometric]').text()).toBe(en.onboarding.biometric.enabledSecure)
})
