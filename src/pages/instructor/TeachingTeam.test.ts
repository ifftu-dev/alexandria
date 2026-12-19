import { mount, flushPromises } from '@vue/test-utils'
import { createRouter, createMemoryHistory } from 'vue-router'
import { expect, it, vi } from 'vitest'
import { i18n, setActiveLocale } from '@/i18n'
import { loadLocaleMessages } from '@/i18n/loadLocale'
import TeachingTeam from './TeachingTeam.vue'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))

it('lets the course owner delegate release to a named assistant and open their escalated review', async () => {
  const entry = { staff_did: 'did:ta', role: 'teaching_assistant', can_release_grades: false }
  invoke.mockImplementation(async (cmd, args) => {
    if (cmd === 'course_staff_list_my_courses') return [{ course_id: 'botany', course_title: 'Botany', owner_did: 'did:owner', capabilities: { role: 'owner', can_review: true, can_manage_staff: true } }]
    if (cmd === 'course_staff_get_list') return { payload: { entries: [entry] } }
    if (cmd === 'course_staff_set_member') return { payload: { entries: [{ ...entry, can_release_grades: args.canReleaseGrades }] } }
    if (cmd === 'irl_staff_review') return { reviewer_did: args.action.reviewer_did }
    if (cmd === 'instructor_inbox') return [{ kind: 'irl_submission', id: 'a', target_id: 'a', review_course_id: 'botany', reviewer_did: 'did:owner', title: 'Draw the leaf', created_at: 'unknown', review_reason: 'escalated', subtitle: 'Course activity', delivery: 'queued' }]
    if (cmd === 'get_local_did') return 'did:owner'
    if (cmd === 'resolve_display_names') return { 'did:ta': 'Asha Rao' }
    if (cmd === 'resolve_profiles') return []
    if (cmd === 'list_courses') return []
    if (cmd === 'search_people') return []
    throw Error(cmd)
  })
  const router = createRouter({ history: createMemoryHistory(), routes: [{ path: '/:pathMatch(.*)*', component: TeachingTeam }] })
  await router.push('/instructor/team')
  const wrapper = mount(TeachingTeam, { global: { plugins: [i18n, router] } })
  await flushPromises()
  expect(wrapper.text()).toContain('Open escalations (1)')
  expect(wrapper.text()).toContain('Saved on this device. Waiting for the course inbox.')
  expect(wrapper.text()).toContain('Escalated review')
  expect(wrapper.get('[data-testid="team-staff"]').text()).toContain('Asha Rao')
  expect(wrapper.text()).not.toContain('did:ta')
  await wrapper.get('button[aria-label="More for Asha Rao"]').trigger('click')
  await wrapper.get('[role="menuitemcheckbox"]').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('course_staff_set_member', { courseId: 'botany', staffDid: 'did:ta', role: 'teaching_assistant', canReleaseGrades: true })
  expect(wrapper.get('article select').findAll('option').map(o => o.text())).toContain('Asha Rao')
  await wrapper.get('article select').setValue('did:ta')
  await wrapper.findAll('button').find(b => b.text() === 'Reassign')!.trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('irl_staff_review', { courseId: 'botany', attemptId: 'a', action: { kind: 'assign', reviewer_did: 'did:ta' } })
  await wrapper.get('a[href*="/review/a"]').trigger('click')
  await flushPromises()
  expect(router.currentRoute.value.query.course).toBe('botany')
  await loadLocaleMessages('fr')
  try {
    setActiveLocale('fr')
    await flushPromises()
    expect(wrapper.text()).toContain('Évaluation transmise à l’auteur')
  } finally {
    setActiveLocale('en')
    wrapper.unmount()
  }
})
