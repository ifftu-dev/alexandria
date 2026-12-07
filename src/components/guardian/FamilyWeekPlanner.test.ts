import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { expect, it, vi } from 'vitest'
import FamilyWeekPlanner from './FamilyWeekPlanner.vue'
import guardian from '@/locales/en/guardian.json'
import common from '@/locales/en/common.json'
import { familyPlannerFixture } from '../../../tests/desktop-ui/familyPlannerFixture'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: vi.fn() }))

async function openPlanner() {
  const page = mount(FamilyWeekPlanner, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { guardian, common } } })],
      stubs: { teleport: true },
    },
  })
  await flushPromises()
  return page
}

it('keeps separate sibling outcomes and requires confirmation before recording a response', async () => {
  const names = ['Mira', 'Theo']
  const week = familyPlannerFixture()
  invoke.mockReset().mockResolvedValue(week)
  const wrapper = await openPlanner()
  expect(wrapper.text()).toContain('15 min this week')
  const roles = wrapper.findAll('[data-planner-role]')
  expect(roles.map((r) => r.get('h4').text())).toEqual(names)
  expect(roles.map(role => role.get('[role=img]').attributes('aria-label'))).toEqual(['Garden · Solid', 'Stars · Striped'])
  expect(roles[0]!.text()).toContain('Finished')
  expect(roles[1]!.findAll('button').map(b => b.text())).not.toContain('My response')
  expect(wrapper.findAll('option').map(o => o.element.value)).not.toContain('learner_proposal')
  wrapper.unmount()
})

it('plans an activity with two real children, one materials list and an ordered pair of roles', async () => {
  invoke.mockReset().mockResolvedValue({ ...familyPlannerFixture(), activities: [], duration_minutes: 0 })
  const page = await openPlanner()
  await page
    .findAll('button')
    .find((b) => b.text() === 'Plan an activity')!
    .trigger('click')
  const form = page.get('[role="dialog"] form')
  await form.get('[name="title"]').setValue('Buttons')
  await form.get('textarea').setValue('buttons\nstring')
  for (const box of form.findAll('input[type="checkbox"]')) await box.setValue(true)
  const roles = form.findAll('input[name="role"]')
  await roles[0]!.setValue('Sort')
  await roles[1]!.setValue('Count')
  await form.trigger('submit')
  expect(invoke).toHaveBeenCalledWith('family_planner_edit', {
    edit: expect.objectContaining({
      kind: 'plan',
      title: 'Buttons',
      duration_minutes: 15,
      materials: ['buttons', 'string'],
      roles: [
        { child_key: 'Mira', role_title: 'Sort', role_prompt: '' },
        { child_key: 'Theo', role_title: 'Count', role_prompt: '' },
      ],
    }),
  })
  page.unmount()
})

it('keeps the guardian proposal pending until the learner acts in their notebook', async () => {
  invoke
    .mockReset()
    .mockResolvedValue({
      children: [
        { child_key: 'did:mira', display_name: 'Mira', chart_pattern: 'solid', accent_color: 'copper' },
      ],
      activities: [],
      carry_over: [],
      duration_minutes: 0,
      observations: [],
      goals: [
        {
          id: 'g',
          child_key: 'did:mira',
          title: 'Learn weaving',
          authorship: 'adult_assigned',
          status: 'proposed',
          proposed_by: 'guardian',
          guardian_accepted: true,
          learner_accepted: false,
        },
      ],
    })
  const page = await openPlanner()
  expect(page.text()).toContain('Learn weaving')
  expect(page.findAll('button').map(b => b.text())).not.toContain('Accept goal')
  page.unmount()
})
