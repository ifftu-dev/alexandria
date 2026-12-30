import { mount, flushPromises } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import { useCatalogArrivals } from './useCatalogArrivals'
import { setProfileSessionToken } from './profileSession'

const { invoke, stop, listen } = vi.hoisted(() => ({
  invoke: vi.fn(), stop: vi.fn(), listen: vi.fn(),
}))
vi.mock('@tauri-apps/api/event', () => ({ listen }))
vi.mock('./useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))

afterEach(() => {
  setProfileSessionToken(null)
  vi.unstubAllGlobals()
  vi.resetAllMocks()
})

function setup() {
  vi.stubGlobal('__TAURI_INTERNALS__', {})
  setProfileSessionToken('a')
  const update = vi.fn()
  listen.mockResolvedValue(stop)
  const wrapper = mount({ setup() { useCatalogArrivals(update); return () => null } })
  const emit = (id: string, session = 'a') => listen.mock.calls[0]![1]({ payload: [session, id] })
  return { wrapper, emit, update }
}

it('refreshes a mounted list after a new course and skips unrelated sessions', async () => {
  const { wrapper, emit, update } = setup()
  invoke.mockResolvedValueOnce(1).mockResolvedValueOnce([{ title: 'Sorting' }])
  emit('ignored', 'other')
  emit('new')
  await flushPromises()
  expect(invoke.mock.calls).toEqual([
    ['hydrate_catalog_courses', { courseId: 'new', limit: 1 }],
    ['list_courses'],
  ])
  expect(update).toHaveBeenCalledWith([{ title: 'Sorting' }])
  wrapper.unmount()
  expect(stop).toHaveBeenCalledOnce()
})

it('discards a result when a profile locks during hydration', async () => {
  const { wrapper, emit, update } = setup()
  invoke.mockResolvedValueOnce(1)
  emit('new')
  setProfileSessionToken(null)
  await flushPromises()
  expect(invoke).toHaveBeenCalledOnce()
  expect(update).not.toHaveBeenCalled()
  wrapper.unmount()
})
