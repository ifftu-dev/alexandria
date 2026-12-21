import { flushPromises, shallowMount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import { createRouter, createWebHistory, RouterView } from 'vue-router'
import Session from './Session.vue'
import { AppModal } from '@/components/ui'
import en from '@/locales/en'
const mocks = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => undefined) }))
vi.mock('@tauri-apps/plugin-os', () => ({ platform: () => 'ios' }))

function stubSession(requiresGuardian: boolean, kind = 'tutoring') {
  mocks.invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === 'tutoring_status') return {
      requires_guardian: requiresGuardian, session_id: 'room', session_title: 'Fixture', invitation: 'original-host-ticket',
      ticket: 'local-share-ticket', audio_enabled: false, video_enabled: false, peers: [], started_at: Date.now(),
    }
    if (command === 'tutoring_list_sessions') return [{ id: 'room', title: 'Fixture', kind }]
    return null
  })
}

async function mountSession(path = '/tutoring/room', forwardEntry = false) {
  const history = createWebHistory()
  const router = createRouter({ history, routes: [
    { path: '/tutoring', component: { template: '<div />' } },
    { name: 'tutoring-session', path: '/tutoring/:id', component: Session },
    { name: 'interview-call', path: '/interview-call/:id', component: Session },
  ] })
  await router.replace('/tutoring')
  await router.push(path)
  if (forwardEntry) {
    await router.push('/tutoring')
    const returned = new Promise<void>(resolve => {
      const remove = router.afterEach(() => { remove(); resolve() })
    })
    router.back()
    await returned
  }
  const page = shallowMount(RouterView, { global: { stubs: {
    Session: false,
    CallShell: { template: '<div><slot name="controls" :phone="false" :open-panel="() => {}" /></div>' },
    LiveSessionControls: false,
  }, plugins: [router, createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  return { page, router, history }
}

it.each([true, false])('leaves on the first action and blocks the original inviter only when chosen (%s)', async block => {
  stubSession(true)
  const { page, history } = await mountSession()
  const control = page.findAll('button').find(b => b.text() === (block ? 'Leave and block host' : 'Leave'))
  expect(control?.exists()).toBe(true)
  await control!.trigger('click')
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('tutoring_leave_room')
  if (block) expect(mocks.invoke).toHaveBeenCalledWith('safety_block_invitation', { ticket: 'original-host-ticket' })
  else expect(mocks.invoke.mock.calls.some(call => call[0] === 'safety_block_invitation')).toBe(false)
  page.unmount()
  history.destroy()
})

it.each([
  ['/tutoring/room', 'back'],
  ['/interview-call/room', 'forward'],
] as const)('keeps an active call at %s when browser history moves %s', async (path, direction) => {
  stubSession(false, path.startsWith('/interview-call/') ? 'interview_candidate' : 'tutoring')
  const { page, router, history } = await mountSession(path, direction === 'forward')
  try {
    const aborted = new Promise<boolean>(resolve => {
      const remove = router.afterEach((_to, _from, failure) => { remove(); resolve(Boolean(failure)) })
    })
    window.history[direction]()
    expect(await aborted).toBe(true)
    await vi.waitFor(() => expect(window.location.pathname).toBe(path))
    expect(router.currentRoute.value.path).toBe(path)
    const leave = page.findAllComponents(AppModal).find(modal => modal.props('title') === en.tutoring.leave.title)
    expect(leave?.props('open')).toBe(true)
    leave?.vm.$emit('close')
    await flushPromises()
    expect(leave?.props('open')).toBe(false)
    expect(mocks.invoke).not.toHaveBeenCalledWith('tutoring_leave_room')
  } finally {
    page.unmount()
    history.destroy()
  }
})
