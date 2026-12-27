import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { computed, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'

import en from '@/locales/en'
import type { Avatar } from '@/types'
import ProfilePictureEditor from './ProfilePictureEditor.vue'

const save = vi.hoisted(() => vi.fn())
const profile = ref<{ id: string; display_name: string; avatar: Avatar } | null>(null)
vi.mock('@/composables/useProfiles', () => ({ useProfiles: () => ({
  activeProfile: profile, activeIdentity: ref({ username: 'asha_rao' }), displayName: computed(() => profile.value?.display_name ?? null), setProfileAvatar: save,
}) }))

let w: VueWrapper
const dialog = () => document.querySelector<HTMLElement>('[role="dialog"]')
const inDialog = <T extends HTMLElement = HTMLElement>(selector: string) => dialog()!.querySelector<T>(selector)!
const press = async (selector: string) => { inDialog(selector).click(); await flushPromises() }
async function show(avatar: Avatar) {
  profile.value = { id: 'one', display_name: 'Asha Rao', avatar }
  w = mount(ProfilePictureEditor, { props: { shuffleLabel: 'Shuffle' }, attachTo: document.body, global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })], stubs: { transition: true },
  } })
}
async function edit(avatar: Avatar) {
  await show(avatar)
  await w.get('[data-edit-picture]').trigger('click')
  await flushPromises()
}
async function shuffle() {
  await w.get('[data-shuffle-picture]').trigger('click')
  await flushPromises()
}
const character: Avatar = { kind: 'folio', value: { seed: 'char-v1-1-4-2-3' } }

beforeEach(() => {
  save.mockReset()
  save.mockImplementation(async (_id: string, avatar: Avatar) => { profile.value = { ...profile.value!, avatar } })
  vi.spyOn(console, 'error').mockImplementation(() => {})
})
afterEach(() => { w.unmount(); vi.restoreAllMocks() })

it('opens on the saved character and changes only the part that was edited', async () => {
  await edit(character)
  const picked = Array.from(dialog()!.querySelectorAll<HTMLInputElement>('input:checked'), input => input.value)
  expect(picked).toEqual(['1', '2', '4', '3'])
  expect(save).not.toHaveBeenCalled()
  await press('[aria-label="Lilac"]')
  await press('[data-use-picture]')
  expect(save.mock.calls).toEqual([['one', { kind: 'folio', value: { seed: 'char-v1-1-4-1-3' } }]])
  expect(dialog()).toBeNull()
})

it('saves nothing when cancelled or left as it was, even after a surprise', async () => {
  await edit(character)
  await press('[data-surprise]')
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(dialog()).toBeNull()
  await w.get('[data-edit-picture]').trigger('click')
  await flushPromises()
  await press('[data-use-picture]')
  expect(save).not.toHaveBeenCalled()
  expect(dialog()).toBeNull()
})

it('keeps saved Folio artwork first on offer', async () => {
  await edit({ kind: 'folio', value: { seed: 'ax-0123456789abcdef' } })
  expect(inDialog<HTMLInputElement>('input:checked').value).toBe('ax-0123456789abcdef')
  await press('[data-more-folios]')
  expect(inDialog<HTMLInputElement>('input:checked').value).toBe('ax-0123456789abcdef')
})

it('keeps the draft after a failed save, says so, and can try again', async () => {
  await edit(character)
  await press('[aria-label="Fox"]')
  save.mockRejectedValueOnce(new Error('disk full'))
  await press('[data-use-picture]')
  expect(inDialog('[role="alert"]').textContent).toBe(en.onboarding.maker.failed)
  expect(inDialog<HTMLInputElement>('[aria-label="Fox"]').checked).toBe(true)
  expect(profile.value?.avatar).toEqual(character)
  await press('[data-use-picture]')
  expect(profile.value?.avatar).toEqual({ kind: 'folio', value: { seed: 'char-v1-0-4-2-3' } })
  expect(dialog()).toBeNull()
})

it('saves once and stays open while a save is running', async () => {
  await edit(character)
  await press('[aria-label="Fox"]')
  let finish: () => void = () => {}
  save.mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve }))
  await press('[data-use-picture]')
  await press('[data-use-picture]')
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(save).toHaveBeenCalledOnce()
  expect(dialog()).not.toBeNull()
  finish()
  await flushPromises()
  expect(dialog()).toBeNull()
})

it('shuffles Folio artwork straight away, and says when that could not be saved', async () => {
  await show({ kind: 'folio', value: { seed: 'ax-0123456789abcdef' } })
  await shuffle()
  expect(dialog()).toBeNull()
  expect(save).toHaveBeenCalledOnce()
  expect(save.mock.calls[0]).toEqual(['one', { kind: 'folio', value: { seed: expect.stringMatching(/^ax-[0-9a-f]{16}$/) } }])
  save.mockRejectedValueOnce(new Error('disk full'))
  await shuffle()
  expect(w.get('[role="alert"]').text()).toBe(en.onboarding.maker.failed)
  await shuffle()
  expect(w.find('[role="alert"]').exists()).toBe(false)
})

it('never shuffles over a character without asking', async () => {
  await show(character)
  await shuffle()
  expect(save).not.toHaveBeenCalled()
  expect(inDialog('[data-tab="folio"]').getAttribute('aria-selected')).toBe('true')
  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(profile.value?.avatar).toEqual(character)
})
