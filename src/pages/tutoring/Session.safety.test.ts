import { flushPromises, shallowMount } from '@vue/test-utils'
import { expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import Session from './Session.vue'
import en from '@/locales/en'
const mocks = vi.hoisted(() => ({ invoke: vi.fn(), push: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => undefined) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { id: 'room' }, path: '/tutoring/room', query: {} }),
  useRouter: () => ({ push: mocks.push }), onBeforeRouteLeave: vi.fn(),
}))
it.each([true, false])('leaves on the first action and blocks the original inviter only when chosen (%s)', async block => {
  mocks.invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === 'tutoring_status') return {
      requires_guardian: true, session_id: 'room', session_title: 'Fixture', invitation: 'original-host-ticket',
      ticket: 'local-share-ticket', audio_enabled: false, video_enabled: false, peers: [], started_at: Date.now(),
    }
    if (command === 'tutoring_list_sessions') return [{ id: 'room', title: 'Fixture', kind: 'tutoring' }]
    return null
  })
  const page = shallowMount(Session, { global: { stubs: {
    CallShell: { template: '<div><slot name="controls" :phone="false" :open-panel="() => {}" /></div>' },
    LiveSessionControls: false,
  }, plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })] } })
  await flushPromises()
  const control = page.findAll('button').find(b => b.text() === (block ? 'Leave and block host' : 'Leave'))
  expect(control?.exists()).toBe(true)
  await control!.trigger('click')
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('tutoring_leave_room')
  if (block) expect(mocks.invoke).toHaveBeenCalledWith('safety_block_invitation', { ticket: 'original-host-ticket' })
  else expect(mocks.invoke.mock.calls.some(call => call[0] === 'safety_block_invitation')).toBe(false)
  page.unmount()
})
