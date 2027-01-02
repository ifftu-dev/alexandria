import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import { i18n } from '@/i18n'
import { useOmniSearch } from '@/composables/useOmniSearch'
import OmniSearch from './OmniSearch.vue'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }), useRoute: () => ({ path: '/home', query: {}, params: {} }) }))
vi.mock('@/composables/useKeyboardShortcuts', () => ({ useKeyboardShortcuts: () => ({ registerAction: () => {}, activeKeys: () => '', dispatchAction: () => true }), activeKeys: () => '', canDispatch: () => true }))

const search = useOmniSearch()
const pointer = (coarse: boolean) => vi.stubGlobal('matchMedia', (query: string) => ({
  matches: query.includes('coarse') && coarse, addEventListener: () => {}, removeEventListener: () => {},
}))
beforeEach(() => pointer(false))

async function mountSearch() {
  const wrapper = mount(OmniSearch, { global: { plugins: [i18n], stubs: { teleport: true, transition: false, 'transition-group': false } } })
  search.open()
  await flushPromises()
  return wrapper
}

afterEach(() => { search.close(); vi.clearAllMocks(); vi.unstubAllGlobals() })

test.each([[false, 8], [true, 5]] as const)('coarse pointer %s displays %i recent searches after three opened items', async (coarse, count) => {
  pointer(coarse)
  const searches = Array.from({ length: 10 }, (_, i) => ({ id: String(i), query: 'Search ' + i }))
  const items = Array.from({ length: 5 }, (_, i) => ({ id: 'skill:' + i, kind: 'skill', title: 'Skill ' + i, route: '/skills/' + i }))
  mocks.invoke.mockImplementation(async command => command === 'search_history_list' ? { searches, items } : [])
  const wrapper = await mountSearch()
  expect(wrapper.findAll('p').map(p => p.text())).toEqual(['Jump back in', 'Recent searches'])
  const rows = wrapper.findAll('[data-omni-selected]')
  expect(rows).toHaveLength(count + 3)
  expect(rows[3]!.text()).toBe('Search 0')
  expect(rows[0]!.text()).toContain('Skill 0')
  await rows[0]!.trigger('mousemove')
  expect(rows[0]!.attributes('data-omni-selected')).toBe('true')
  await rows[0]!.trigger('click')
  await flushPromises()
  expect(mocks.push).toHaveBeenCalledWith('/skills/0')
  expect(mocks.invoke).toHaveBeenCalledWith('search_history_record', { query: null, item: expect.objectContaining({ id: 'skill:0' }) })
  wrapper.unmount()
})

test('choosing recent text runs a fresh search and an empty history restores the starting hint', async () => {
  const history = { searches: [{ id: 'q', query: 'Sorting' }], items: [] }
  mocks.invoke.mockImplementation(async command => {
    if (command === 'search_history_list') return history
    if (command === 'list_skills') return [{ id: 's1', name: 'Sorting methods' }]
    return []
  })
  const wrapper = await mountSearch()
  const field = wrapper.get('[role=combobox]')
  expect(field.attributes('aria-haspopup')).toBe('grid')
  expect(wrapper.get('[role=grid]').attributes('id')).toBe(field.attributes('aria-controls'))
  await wrapper.get('[data-omni-selected]').trigger('click')
  expect(wrapper.get('input').element.value).toBe('Sorting')
  await vi.waitFor(() => expect(wrapper.text()).toContain('Sorting methods'))
  expect(field.attributes('aria-haspopup')).toBe('listbox')
  const listbox = wrapper.get('[role=listbox]')
  expect(listbox.attributes('id')).toBe(field.attributes('aria-controls'))
  const group = listbox.get('[role=group]')
  expect(wrapper.get(`[id="${group.attributes('aria-labelledby')}"]`).text()).toBe('Best matches')
  expect(group.get('[role=option]').attributes('id')).toBe(field.attributes('aria-activedescendant'))
  expect(wrapper.text()).toContain('1 result')
  expect(mocks.invoke).not.toHaveBeenCalledWith('search_history_record', expect.anything())
  history.searches.length = 0
  await wrapper.get('input').setValue('')
  await flushPromises()
  expect(wrapper.text()).toContain('Start typing')
  expect(wrapper.findAll('[data-omni-selected]')).toHaveLength(0)
  wrapper.unmount()
})
