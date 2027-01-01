import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import en from '@/locales/en'
import Onboarding from './Onboarding.vue'

const api = vi.hoisted(() => ({ invoke: vi.fn(), create: vi.fn(), restore: vi.fn(), replace: vi.fn(), persistLook: vi.fn(), add: vi.fn(), biometric: vi.fn(), store: vi.fn() }))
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
vi.mock('@/composables/useAppearance', async (real) => ({ ...await real<object>(), accentFor: () => 'indigo' }))
vi.mock('@/composables/useWorkspace', () => ({ useWorkspace: () => ({ add: api.add }) }))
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

const usernameField = () => w.get<HTMLInputElement>('.onb-username').element.value

it('suggests a username from the first name, and looks it up only once the name is finished', async () => {
  await begin('create')
  await w.get('.onb-name').setValue('Zo')
  const digits = usernameField().replace('zo', '')
  await w.get('.onb-name').setValue('Zoë Rao')
  expect(usernameField()).toBe(`zoe${digits}`)
  await vi.advanceTimersByTimeAsync(1000)
  expect(api.invoke).not.toHaveBeenCalled()
  expect(w.text()).toContain('This is how people find you')
  await w.get('.onb-name').trigger('blur')
  await w.get('.onb-name').trigger('blur')
  await flushPromises()
  expect(api.invoke.mock.calls).toEqual([['check_username_availability', { username: `zoe${digits}` }]])
  expect(w.find('.onb-state--available').exists()).toBe(true)
})

it('keeps the username somebody typed or cleared when the name changes', async () => {
  await begin('create')
  await w.get('.onb-name').setValue('Asha')
  await w.get('.onb-username').setValue('night_owl')
  await vi.advanceTimersByTimeAsync(500)
  expect(api.invoke.mock.calls).toEqual([['check_username_availability', { username: 'night_owl' }]])
  await w.get('.onb-name').setValue('Asha Rao')
  expect(usernameField()).toBe('night_owl')
  await fillYou('')
  await w.get('.onb-name').setValue('Asha R')
  expect(usernameField()).toBe('')
  await next()
  expect(w.text()).toContain(en.onboarding.errors.usernameInvalid)
})

it('looks up a suggestion accepted without leaving the name field, and comes back if it is taken', async () => {
  await begin('create')
  const [day, month, year] = w.findAll('.bd-input')
  await day!.setValue('08'); await month!.setValue('03'); await year!.setValue('1994')
  await w.get('.onb-name').setValue('Asha Rao')
  const suggested = usernameField()
  api.invoke.mockReset()
  api.invoke.mockResolvedValue({ available: false, authoritative: true })
  await next()
  await next()
  expect(api.invoke.mock.calls).toEqual([['check_username_availability', { username: suggested }]])
  await next()
  await fillPasswords()
  await next()
  expect(api.create).not.toHaveBeenCalled()
  expect(w.text()).toContain(en.onboarding.errors.usernameTaken)
  await w.get('.onb-username').setValue('asha_rao')
  expect(w.text()).not.toContain(en.onboarding.errors.usernameTaken)
})

it('leaves the username to somebody restoring, who already has one', async () => {
  await begin('restore')
  await w.get('.onb-name').setValue('Asha Rao')
  await w.get('.onb-name').trigger('blur')
  await flushPromises()
  expect(usernameField()).toBe('')
  expect(api.invoke).not.toHaveBeenCalled()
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
  await next()
  expect(w.text()).toContain(en.onboarding.extras.heading)
  for (const id of ['teach', 'family', 'hiring']) await w.get(`[data-extra="${id}"]`).trigger('click')
  await next()
  await next()
  expect(w.text()).toContain(en.onboarding.password.noRecoveryWarning)
  expect(w.text()).toContain('no automatic cloud backup')
  await fillPasswords()
  await next()
  expect(api.create.mock.calls[0]?.[4]).toEqual({ roles: ['learner', 'instructor', 'parent'], birthdate: '1994-03-08' })
  expect(api.add.mock.calls.flat()).toEqual(['teach', 'family', 'hiring'])
  expect(w.text()).toContain('not your local files or learning history')
  await next()
  await w.get('[data-goals-done]').trigger('click')
  expect(w.text()).toContain(en.onboarding.linkChild.heading)
  expect(api.replace).not.toHaveBeenCalled()
  await w.get('[data-skip-link]').trigger('click')
  expect(api.replace).toHaveBeenCalledWith('/guardian')
})

it('leaves Learn alone when the extra workspaces are skipped', async () => {
  await begin('create')
  await fillYou()
  await next()
  await w.get('[data-extra="teach"]').trigger('click')
  await w.get('[data-skip-extras]').trigger('click')
  await next()
  await fillPasswords()
  await next()
  expect(api.create.mock.calls[0]?.[4]).toEqual({ roles: ['learner'], birthdate: '1994-03-08' })
  expect(api.add).not.toHaveBeenCalled()
})

it('restores past the look in one tap, without writing a look, and reports biometrics', async () => {
  api.biometric.mockResolvedValue(true)
  api.store.mockResolvedValue('secure')
  await begin('restore')
  await fillYou()
  await next()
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

async function openMaker() {
  await w.get('[data-personalise]').trigger('click')
  await flushPromises()
  return (selector: string) => document.querySelector<HTMLElement>(`[role="dialog"] ${selector}`)!
}
async function choose(dialog: (selector: string) => HTMLElement, label: string) {
  dialog(`[aria-label="${label}"]`).click()
  await flushPromises()
}
const pictures = () => w.findAll<HTMLInputElement>('input[name="onb-picture"]').map(input => input.element)

it.each(['create', 'restore'] as const)('saves the character somebody made with a new wallet (%s)', async (mode) => {
  await begin(mode)
  await fillYou('asha_rao', '2016')
  await next()
  await next()
  expect(pictures()).toHaveLength(4)
  const dialog = await openMaker()
  await choose(dialog, 'Owl')
  await choose(dialog, 'Moss')
  await choose(dialog, 'Blue')
  dialog('input[name$="-touch"][value="3"]').click()
  dialog('[data-use-picture]').click()
  await flushPromises()
  expect(pictures().filter(input => input.checked).map(input => input.value)).toEqual(['char-v1-1-4-2-3'])
  await next()
  if (mode === 'restore') await w.get('.onb-phrase').setValue(Array.from({ length: 12 }, () => 'orbit').join(' '))
  await fillPasswords()
  await next()
  const saved = mode === 'create' ? api.create.mock.calls[0]?.[3] : api.restore.mock.calls[0]?.[4]
  expect(saved).toEqual({ kind: 'folio', value: { seed: 'char-v1-1-4-2-3' } })
})

it('drops an unfinished character when the maker is closed', async () => {
  await begin('create')
  await fillYou()
  await next()
  await next()
  const before = pictures().map(input => [input.value, input.checked])
  const dialog = await openMaker()
  dialog('[data-surprise]').click()
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(pictures().map(input => [input.value, input.checked])).toEqual(before)
})

it('still offers Folio artwork, and keeps the chosen one while more are drawn', async () => {
  await begin('create')
  await fillYou()
  await next()
  await next()
  const dialog = await openMaker()
  dialog('[data-tab="folio"]').click()
  await flushPromises()
  await choose(dialog, 'Picture 3')
  const chosen = () => dialog('input[name$="-folio"]:checked') as HTMLInputElement
  const seed = chosen().value
  expect(seed).toMatch(/^ax-[0-9a-f]{16}$/)
  dialog('[data-more-folios]').click()
  await flushPromises()
  expect(chosen().value).toBe(seed)
  dialog('[data-use-picture]').click()
  await flushPromises()
  await next(); await fillPasswords(); await next()
  expect(api.create.mock.calls[0]?.[3]).toEqual({ kind: 'folio', value: { seed } })
})

it('draws more Folio pictures beside the chosen one without opening the maker', async () => {
  await begin('create')
  await fillYou()
  await next()
  await next()
  const chosen = pictures().find(input => input.checked)!.value
  await w.get(`[aria-label="${en.onboarding.look.more}"]`).trigger('click')
  expect(document.querySelector('[role="dialog"]')).toBeNull()
  expect(pictures().find(input => input.checked)!.value).toBe(chosen)
  expect(pictures().slice(1).every(input => /^ax-[0-9a-f]{16}$/.test(input.value))).toBe(true)
})
