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
vi.mock('@/components/interviews/InterviewRoundCard.vue', () => ({ default: { template: '<i data-testid="rounds" />' } }))
vi.mock('@/components/applications/LearningPlanSheet.vue', () => ({ default: { props: ['open'], template: '<i v-if="open" data-testid="plan-sheet" />' } }))
vi.mock('@/components/ui', () => ({
  AppAlert: { template: '<p class="alert"><slot /></p>' },
  AppButton: { emits: ['click'], template: '<button @click="$emit(\'click\')"><slot /></button>' },
  AppSpinner: { template: '<span />' },
  ConfirmDialog: { props: ['open'], emits: ['confirm'], template: '<div v-if="open" data-testid="confirm"><button data-testid="confirm-yes" @click="$emit(\'confirm\')">ok</button></div>' },
  EmptyState: { props: ['title'], template: '<p>{{ title }}</p>' },
}))

const BOOKED_PAST = { round_id: 'r-1', title: 'Skills interview', status: 'booked', starts_at: '2026-12-01T10:00:00Z', duration_minutes: 60, no_show: null, no_show_reported_at: null }

function detail(state: string, phase = 'shared', extra: Record<string, unknown> = {}) {
  return {
    application: {
      id: 'app-1', organisation: 'Example Org', title: 'Engineer', state, receipt_id: 'ABCD-EFGH',
      public_stage: 'submitted', public_stage_label: 'Submitted', created_at: '2026-12-01T00:00:00Z',
      submitted_at: '2026-12-01T00:00:00Z', withdraw_requested_at: state === 'submitted' ? null : '2026-12-02T00:00:00Z',
      withdrawn_at: state === 'withdrawn' ? '2026-12-03T00:00:00Z' : null, share_days: 30,
    },
    shares: [{ id: 's-1', credential_id: 'cred-1', phase, expires_at: '2027-01-01T00:00:00Z', revoked_at: null }],
    form: { display_name: '', email: '', summary: '', answers: {}, referral_confirmed: false },
    questions: [], events: [], stages: [], messages: [], feedback: null, rounds: [],
    ...extra,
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

it('offers the no-show report only for a booked interview whose start has passed, and sends it once confirmed', async () => {
  const later = { ...BOOKED_PAST, round_id: 'r-2', starts_at: '2099-01-01T10:00:00Z' }
  invoke.mockImplementation(async () => detail('submitted', 'shared', { rounds: [BOOKED_PAST, later] }))
  const wrapper = mount(Application)
  await flushPromises()
  expect(wrapper.findAll('[data-testid=no-show]')).toHaveLength(1)
  await wrapper.get('[data-testid=report-no-show]').trigger('click')
  await wrapper.get('[data-testid=confirm-yes]').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenCalledWith('application_report_no_show', { id: 'app-1', roundId: 'r-1' })
})

it('says a no-show report is sent but not confirmed while it waits, and already recorded when Cloud says so', async () => {
  invoke.mockImplementation(async () => detail('submitted', 'shared', { rounds: [{ ...BOOKED_PAST, no_show: 'pending' }] }))
  const wrapper = mount(Application)
  await flushPromises()
  expect(wrapper.find('[data-testid=no-show-pending]').text()).toContain('hiring.noShow.pending')
  expect(wrapper.find('[data-testid=report-no-show]').exists()).toBe(false)

  invoke.mockImplementation(async () => detail('submitted', 'shared', { rounds: [{ ...BOOKED_PAST, no_show: 'already_recorded' }] }))
  const again = mount(Application)
  await flushPromises()
  expect(again.find('[data-testid=no-show-already]').text()).toContain('hiring.noShow.alreadyRecorded')
  expect(again.find('[data-testid=report-no-show]').exists()).toBe(false)
  expect(again.text()).not.toContain('hiring.noShow.reported')
})

it('shows received feedback per skill and opens the learning plan from it', async () => {
  const feedback = {
    application_id: 'app-1', state: 'sent', due_at: null, working_days: 5, country: 'IN', sent_at: '2026-12-05T00:00:00Z',
    criteria: [{ skill_id: 'rust', asked_level: 3, shown_level: 2, result: 'partly', evidence: 'Needed prompting.' }],
    signature: 'unchecked', signed_by: null, signed_domain: null, plan_made_at: null,
  }
  invoke.mockImplementation(async () => detail('submitted', 'shared', { feedback }))
  const wrapper = mount(Application)
  await flushPromises()
  expect(wrapper.findAll('[data-testid=feedback-criterion]')).toHaveLength(1)
  // Never claimed as signed unless this device checked the signature.
  expect(wrapper.text()).not.toContain('hiring.feedback.signedBy')
  expect(wrapper.text()).toContain('hiring.feedback.signatureUnchecked')
  await wrapper.get('[data-testid=make-plan]').trigger('click')
  expect(wrapper.find('[data-testid=plan-sheet]').exists()).toBe(true)
})

it('says feedback signed by a key nothing ties to the organisation is signed, signer not confirmed', async () => {
  const feedback = {
    application_id: 'app-1', state: 'sent', due_at: null, working_days: 5, country: 'IN', sent_at: '2026-12-05T00:00:00Z',
    criteria: [], signature: 'unconfirmed', signed_by: null, signed_domain: null, plan_made_at: null,
  }
  invoke.mockImplementation(async () => detail('submitted', 'shared', { feedback }))
  const wrapper = mount(Application)
  await flushPromises()
  expect(wrapper.find('[data-testid=feedback-unsigned]').text()).toContain('hiring.feedback.signatureUnconfirmed')
  expect(wrapper.find('[data-testid=feedback-signed]').exists()).toBe(false)
})

it('shows no feedback duty for a withdrawn application', async () => {
  invoke.mockImplementation(async () => detail('withdrawn', 'revoked', { feedback: { state: 'due', criteria: [] } }))
  const wrapper = mount(Application)
  await flushPromises()
  expect(wrapper.find('[data-testid=feedback-card]').exists()).toBe(false)
})
