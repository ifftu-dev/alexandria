import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { i18n } from '@/i18n'
import PersonSearch from './PersonSearch.vue'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))

const asha = { did: 'did:key:z6MkAsha', display_name: 'Asha Rao', username: 'asha', bio: null, avatar_cid: null }

beforeEach(() => { vi.useFakeTimers() })
afterEach(() => { vi.useRealTimers(); invoke.mockReset() })

function mountSearch() {
  return mount(PersonSearch, { props: { label: 'Find a person', action: 'Add' }, global: { plugins: [i18n] } })
}

it('finds public profiles by name and an exact @username, without printing IDs', async () => {
  invoke.mockImplementation(async (cmd: string, args: { query?: string, username?: string }) => {
    if (cmd === 'search_people') return args.query ? [asha] : []
    if (cmd === 'fetch_user_profile') return { ...asha, did: 'did:key:z6MkOther', display_name: 'Asha Iyer', username: args.username }
    return null
  })
  const wrapper = mountSearch()
  await flushPromises()
  await wrapper.get('input').setValue('@asha')
  expect(wrapper.text()).not.toContain('No public profile')
  await vi.advanceTimersByTimeAsync(500)
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('fetch_user_profile', { did: null, username: 'asha', force: false })
  expect(wrapper.text()).toContain('Asha Iyer')
  expect(wrapper.text()).toContain('Asha Rao')
  expect(wrapper.text()).not.toContain('did:key')
  await wrapper.findAll('button').find(b => b.text() === 'Add')!.trigger('click')
  expect(wrapper.emitted('pick')![0]![0]).toMatchObject({ did: 'did:key:z6MkOther', private: false })
})

it('reaches a private profile only through a pasted ID and labels it private', async () => {
  invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'search_people') return []
    if (cmd === 'fetch_user_profile') throw new Error('this profile is private')
    if (cmd === 'resolve_display_names') return { 'did:key:z6MkHidden': 'Meera' }
    if (cmd === 'resolve_profiles') return []
    return null
  })
  const wrapper = mountSearch()
  await flushPromises()
  await wrapper.get('input').setValue('alexandria://invite/did:key:z6MkHidden')
  await flushPromises()
  const row = wrapper.get('[data-testid="person-by-id"]')
  expect(row.text()).toContain('Meera')
  expect(row.text()).toContain('Private profile')
  expect(row.text()).not.toContain('z6MkHidden')
  await row.get('button').trigger('click')
  expect(wrapper.emitted('pick')![0]![0]).toMatchObject({ did: 'did:key:z6MkHidden', name: 'Meera', private: true })
})

it('says when no public profile matches', async () => {
  invoke.mockResolvedValue([])
  const wrapper = mountSearch()
  await flushPromises()
  await wrapper.get('input').setValue('Nobody Here')
  await vi.advanceTimersByTimeAsync(200)
  await flushPromises()
  expect(wrapper.text()).toContain('No public profile for “Nobody Here”')
})
