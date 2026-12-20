import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import Application from './Application.vue'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('vue-router', () => ({ useRoute: () => ({ params: { id: 'app-1' } }), useRouter: () => ({ push: vi.fn() }) }))
vi.mock('vue-i18n', async () => {
  const { ref } = await import('vue')
  return { useI18n: () => ({ t: (key: string) => key, locale: ref('en') }) }
})
vi.mock('@/composables/usePhoneTopBar', () => ({ usePhoneTopBar: () => undefined }))
vi.mock('@/composables/useSkillPortfolio', async () => {
  const { ref } = await import('vue')
  return { useSkillPortfolio: () => ({ held: ref([]), refresh: async () => undefined, skillName: (id: string) => id }) }
})
vi.mock('@/components/interviews/OrgMark.vue', () => ({ default: { template: '<i />' } }))
vi.mock('@/components/ui', () => ({
  AppAlert: { template: '<p class="alert"><slot /></p>' },
  AppButton: { emits: ['click'], template: '<button @click="$emit(\'click\')"><slot /></button>' },
  AppSpinner: { template: '<span />' },
  ConfirmDialog: { props: ['open'], template: '<div v-if="open" />' },
  EmptyState: { props: ['title'], template: '<p>{{ title }}</p>' },
}))

function detail(state: string, phase = 'shared') {
  return {
    application: {
      id: 'app-1', organisation: 'Example Org', title: 'Engineer', state, receipt_id: 'ABCD-EFGH',
      public_stage: 'submitted', public_stage_label: 'Submitted', created_at: '2026-12-01T00:00:00Z',
      submitted_at: '2026-12-01T00:00:00Z', withdraw_requested_at: state === 'submitted' ? null : '2026-12-02T00:00:00Z',
      withdrawn_at: state === 'withdrawn' ? '2026-12-03T00:00:00Z' : null, share_days: 30,
    },
    shares: [{ id: 's-1', credential_id: 'cred-1', phase, expires_at: '2027-01-01T00:00:00Z', revoked_at: null }],
    form: { display_name: '', email: '', summary: '', answers: {}, referral_confirmed: false },
    questions: [], events: [], stages: [],
  }
}

beforeEach(() => invoke.mockReset())

it('says a withdrawal is pending, not done, until Cloud confirms, and offers a retry', async () => {
  invoke.mockImplementation(async () => detail('withdraw_pending', 'revoke_pending'))
  const wrapper = mount(Application)
  await flushPromises()
  expect(wrapper.get('[data-testid=application-state]').text()).toBe('applications.state.withdraw_pending')
  expect(wrapper.find('[data-testid=withdraw-pending]').exists()).toBe(true)
  expect(wrapper.text()).not.toContain('applications.page.withdrawnAlert')
  expect(wrapper.text()).toContain('applications.page.stopping')
  expect(wrapper.text()).toContain('applications.page.retry')
})

it('says withdrawn only after Cloud confirmed, with no way to withdraw again', async () => {
  invoke.mockImplementation(async () => detail('withdrawn', 'revoked'))
  const wrapper = mount(Application)
  await flushPromises()
  expect(wrapper.get('[data-testid=application-state]').text()).toBe('applications.state.withdrawn')
  expect(wrapper.text()).toContain('applications.page.withdrawnAlert')
  expect(wrapper.find('[data-testid=withdraw-pending]').exists()).toBe(false)
  expect(wrapper.findAll('button').map((b) => b.text())).not.toContain('applications.page.withdraw')
})
