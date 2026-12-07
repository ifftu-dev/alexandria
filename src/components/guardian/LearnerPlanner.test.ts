import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { expect, it, vi } from 'vitest'
import guardian from '@/locales/en/guardian.json'
import learn from '@/locales/en/learn.json'
import common from '@/locales/en/common.json'
import LearnerPlanner from './LearnerPlanner.vue'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
it('confirms the named adult and exact goal in the learner notebook before sending', async () => {
  invoke.mockImplementation(async (command: string) => {
    if (command === 'family_learner_contacts') return [{ route: 'link-a', name: 'Sam' }, { route: 'link-b', name: 'Jo' }]
    if (command === 'family_personal_goals') return ['My own goal']
    return { waiting: 0, declined: 0, plan: { guardian_name: 'Sam', roles: [], goals: [
      { id: 'beans', title: 'Plant beans', authorship: 'adult_assigned', can_accept: true },
    ] } }
  })
  const ui = mount(LearnerPlanner, { global: { plugins: [
    createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, learn, common } } }),
  ] } })
  await flushPromises()
  expect(invoke.mock.calls.filter(([cmd]) => cmd === 'family_learner_plan')).toEqual([])
  await ui.get('select').setValue('link-a')
  await flushPromises()
  await ui.findAll('button').find(b => b.text() === 'Accept goal')!.trigger('click')
  expect(ui.get('section section').text()).toContain('Sam')
  expect(ui.get('section section').text()).toContain('Plant beans')
  expect(invoke).not.toHaveBeenCalledWith('family_learner_plan', expect.objectContaining({ request: expect.anything() }))
  await ui.findAll('button').find(b => b.text() === 'Confirm')!.trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('family_learner_plan', { route: 'link-a', request: { id: expect.any(String), choice: { kind: 'accept', goal_id: 'beans' } } })
  ui.unmount()
})
