import { createI18n } from 'vue-i18n'
import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import SessionPlanner from './SessionPlanner.vue'

const state = vi.hoisted(() => ({
  session: 'profile-a',
  setting: { value: [] as unknown, set: vi.fn() },
}))

vi.mock('@/composables/profileSession', () => ({ getProfileSessionToken: () => state.session }))
vi.mock('@/composables/useSettings', () => ({ useSetting: () => state.setting }))
vi.mock('@/components/ui', () => ({
  AppModal: { props: ['open'], template: '<div v-if="open"><slot /></div>' },
  AppButton: { template: '<button><slot /></button>' },
}))

beforeEach(() => {
  state.session = 'profile-a'
  state.setting.value = []
  state.setting.set.mockReset()
})

function mountPlan() {
  return mount(SessionPlanner, {
    props: { initiallyOpen: true },
    global: { plugins: [createI18n({ legacy: false, locale: 'en', missingWarn: false, fallbackWarn: false })] },
  })
}

it('never overwrites malformed plans or writes a previous profile’s draft after switching', async () => {
  for (const corrupt of [true, false]) {
    state.setting.value = corrupt ? [{ title: 'missing date' }] : []
    const wrapper = mountPlan()
    await wrapper.get('input').setValue('Test')
    await wrapper.get('input[type=datetime-local]').setValue('2099-03-15T15:00')
    if (!corrupt) state.session = 'profile-b'
    await wrapper.get('form').trigger('submit')
    expect(state.setting.set).not.toHaveBeenCalled()
    wrapper.unmount()
  }
})

it('preserves the plan for retry and reports failed writes without leaking backend messages', async () => {
  state.setting.set.mockRejectedValue(new Error('sensitive details'))
  const wrapper = mountPlan()
  await wrapper.get('input').setValue('Graph lab')
  await wrapper.get('input[type=datetime-local]').setValue('2099-03-15T15:00')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(state.setting.set).toHaveBeenCalledOnce()
  expect(wrapper.get('input').element.value).toBe('Graph lab')
  expect(wrapper.get('[role=alert]').text()).toBe('dashboard.quick.unavailable')
  wrapper.unmount()
})
