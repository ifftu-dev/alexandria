import { flushPromises, mount } from '@vue/test-utils'
import type { VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { createMemoryHistory, createRouter } from 'vue-router'
import { createI18n } from 'vue-i18n'

import en from '@/locales/en'
import ProfileSelect from './ProfileSelect.vue'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@/composables/useBiometricVault', () => ({
  biometricSupported: async () => false,
  biometricCredentialExists: async () => false,
  getVaultPasswordViaBiometric: async () => null,
}))

const HOUR = 3_600_000
let wrapper: VueWrapper
let wallets: Record<string, unknown>[]

const wallet = (id: string, display_name: string, hoursAgo: number, extra = {}) => ({
  id, display_name, network_id: 'test', color: '#4f46e5', avatar: { kind: 'folio', value: { seed: `ax-${id}` } },
  created_at: '2026-01-01T00:00:00Z', last_unlocked_at: new Date(Date.now() - hoursAgo * HOUR).toISOString(), ...extra,
})

async function open() {
  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{ path: '/profiles', component: ProfileSelect }, { path: '/onboarding', component: { template: '<p />' } }],
  })
  await router.push('/profiles')
  wrapper = mount(ProfileSelect, {
    attachTo: document.body,
    global: {
      plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })],
      stubs: { Starfield: true, Transition: true },
    },
  })
  await flushPromises()
}

const tiles = () => wrapper.findAll<HTMLButtonElement>('button[data-profile-id]')
const names = () => tiles().map((tile) => tile.get('.wallet-tile__name').text())
const press = async (key: string, on: EventTarget = document.activeElement ?? document.body) => {
  on.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
  await flushPromises()
}

beforeEach(() => {
  wallets = ['River', 'Juniper', 'Ash', 'Juniper', 'Fern', 'Sol'].map((name, i) => wallet(`0000a1b${i}`, name, i))
  invoke.mockImplementation(async (command: string, args?: { id: string }) => {
    if (command === 'delete_profile') wallets = wallets.filter(({ id }) => id !== args?.id)
    return command === 'list_profiles' ? wallets : null
  })
})
afterEach(() => wrapper.unmount())

it('gives no hint of when or in what order wallets were last opened', async () => {
  await open()
  expect(names()).toEqual(['Ash', 'Fern', 'Juniper', 'Juniper', 'River', 'Sol'])
  expect(wrapper.html()).not.toMatch(/just now|\bago\b|never opened/i)
  wrapper.unmount()
  wallets.reverse()
  await open()
  expect(names()).toEqual(['Ash', 'Fern', 'Juniper', 'Juniper', 'River', 'Sol'])
})

it('names each tile with its number and who opens it', async () => {
  wallets = [wallet('0000a1b0', 'Mira', 1, { local_child: true, unlock_mode: 'adult_assisted' })]
  await open()
  expect(tiles()[0]!.attributes('aria-label')).toBe('Mira #A1B0, Child, Adult assisted')
  expect(wrapper.find('input[type=search]').exists()).toBe(false)
  await tiles()[0]!.trigger('click')
  expect(wrapper.get('h1').text()).toBe('Mira')
  expect(wrapper.get('.ps-detail').text()).toMatch(/^Child · \W?#A1B0\W? · Adult assisted$/)
})

it('tells apart two wallets with the same name and the same character', async () => {
  const avatar = { kind: 'folio', value: { seed: 'char-v1-0-1-0-1' } }
  wallets = [wallet('0000a1b0', 'Juniper', 1, { avatar }), wallet('0000a1b1', 'Juniper', 2, { avatar })]
  await open()
  expect(tiles().map((tile) => tile.attributes('aria-label'))).toEqual(['Juniper #A1B0', 'Juniper #A1B1'])
})

it('filters by name or number, says when nothing matches and clears', async () => {
  await open()
  const find = wrapper.get<HTMLInputElement>('input[type=search]')
  await find.setValue('juniper')
  expect(tiles()).toHaveLength(2)
  expect(wrapper.get('[role=status]').text()).toBe('2 matching wallets')
  await find.setValue('a1b4')
  expect(names()).toEqual(['Fern'])
  await find.setValue('nobody')
  expect(tiles()).toHaveLength(0)
  expect(wrapper.get('[role=status]').text()).toBe('No matching wallets.')
  await wrapper.findAll('button').find((button) => button.text() === 'Clear search')!.trigger('click')
  expect(tiles()).toHaveLength(6)
  expect(document.activeElement).toBe(find.element)
})

it('works from the keyboard alone and returns focus to the wallet it left', async () => {
  await open()
  await press('ArrowRight')
  expect(document.activeElement).toBe(tiles()[0]!.element)
  await press('ArrowRight')
  expect(document.activeElement).toBe(tiles()[1]!.element)
  await press('/')
  const find = wrapper.get<HTMLInputElement>('input[type=search]')
  expect(document.activeElement).toBe(find.element)

  await find.setValue('juniper')
  await press('Enter')
  expect(document.activeElement).toBe(tiles()[0]!.element)
  await find.setValue('sol')
  await press('Enter', find.element)
  expect(wrapper.get('h1').text()).toBe('Sol')
  await press('Escape', wrapper.get('input[type=password]').element)
  expect(document.activeElement).toBe(tiles()[0]!.element)
  expect(names()).toEqual(['Sol'])
})

it('keeps Escape from leaving while a wallet is being unlocked', async () => {
  await open()
  invoke.mockImplementation((command: string) => command === 'unlock_profile' ? new Promise(() => {}) : Promise.resolve(null))
  await tiles()[0]!.trigger('click')
  await wrapper.get('input[type=password]').setValue('a password')
  await wrapper.get('form').trigger('submit')
  await press('Escape', wrapper.get('form').element)
  expect(wrapper.get('h1').text()).toBe('Ash')
})
