import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import ApplySheet from './ApplySheet.vue'
import type { Opportunity } from '@/types'

const state = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  backedUp: null as unknown as { value: boolean | null },
  held: null as unknown as { value: unknown[] },
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: state.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: state.push }) }))
vi.mock('vue-i18n', async () => {
  const { ref } = await import('vue')
  return { useI18n: () => ({ t: (key: string) => key, locale: ref('en') }) }
})
vi.mock('@/composables/useSettings', async () => {
  const { ref } = await import('vue')
  state.backedUp = ref<boolean | null>(true)
  return {
    useSettings: () => ({ initialize: async () => undefined, setSetting: vi.fn() }),
    useSetting: () => ({ ref: state.backedUp }),
  }
})
vi.mock('@/composables/useSkillPortfolio', async () => {
  const { ref } = await import('vue')
  state.held = ref<unknown[]>([])
  return {
    useSkillPortfolio: () => ({ held: state.held, refresh: async () => undefined, skillName: (id: string) => `skill:${id}` }),
  }
})
vi.mock('@/composables/useProfiles', async () => {
  const { ref } = await import('vue')
  return { useProfiles: () => ({ activeProfile: ref({ display_name: 'Asha' }) }) }
})
vi.mock('@/components/skills/BloomSteps.vue', () => ({
  default: { props: ['earned', 'aim', 'size'], template: '<i class="bloom" :data-earned="earned" :data-aim="aim" />' },
}))
vi.mock('@/components/ui', () => ({
  AppModal: { props: ['open'], template: '<div v-if="open"><slot name="header" /><slot /><slot name="footer" /></div>' },
  AppButton: { props: ['disabled', 'loading'], emits: ['click'], template: '<button :disabled="disabled" @click="$emit(\'click\')"><slot /></button>' },
  AppInput: { props: ['modelValue', 'label'], emits: ['update:modelValue'], template: '<input :aria-label="label" :value="modelValue" @input="$emit(\'update:modelValue\', $event.target.value)">' },
  AppTextarea: { props: ['modelValue', 'label'], emits: ['update:modelValue'], template: '<textarea :aria-label="label" :value="modelValue" @input="$emit(\'update:modelValue\', $event.target.value)" />' },
  AppAlert: { template: '<p><slot /></p>' },
  AppSpinner: { template: '<span />' },
  EmptyState: { props: ['title'], template: '<p class="empty">{{ title }}</p>' },
}))

const opportunity = {
  id: 'opp-1', organisation: 'Example Org', title: 'Engineer', revision: 1,
  stages: [], effort_minutes: null, process: null, native_requirements: null,
  groups: [{ mode: 'all', minimum: 1, priority: 'required', requirements: [{ skill_id: 'rust', min_bloom: 4 }] }],
} as unknown as Opportunity

const vc = (id: string, subject: Record<string, unknown>) => ({
  id, type: ['VerifiableCredential', 'AssessmentCredential'], issuer: 'did:key:issuer',
  validFrom: '2026-01-01T00:00:00Z', credentialSubject: { id: 'did:key:me', ...subject },
})

function detail(shares: unknown[] = []) {
  return {
    application: { id: 'app-1', share_days: 30, receipt_id: null, state: 'draft' },
    shares, form: { display_name: '', email: '', summary: '', answers: {}, referral_confirmed: false },
    questions: [], events: [], stages: [],
  }
}

beforeEach(() => {
  state.invoke.mockReset()
  state.push.mockReset()
  state.backedUp.value = true
  state.held.value = [vc('cred-rust', { skillId: 'rust', level: 3 }), vc('cred-other', { skillId: 'go', level: 2 })]
  state.invoke.mockImplementation(async (command: string) => {
    if (command === 'org_grants') return { grants: [] }
    if (command === 'application_list') return []
    if (command === 'application_start' || command === 'application_save') return detail()
    return null
  })
})

const create = () => mount(ApplySheet, { props: { open: true, opportunity } })

it('blocks applying without a backed-up recovery phrase and leads to the backup, sending nothing', async () => {
  state.backedUp.value = false
  const wrapper = create()
  await flushPromises()
  expect(wrapper.find('[data-testid=apply-backup]').exists()).toBe(true)
  expect(wrapper.find('[data-testid=apply-questions]').exists()).toBe(false)
  const backUp = wrapper.findAll('button').find((b) => b.text() === 'applications.apply.backup.now')!
  await backUp.trigger('click')
  expect(state.push).toHaveBeenCalledWith({ path: '/settings/security', query: { backup: '1' } })
  expect(state.invoke.mock.calls.map((c) => c[0])).not.toContain('application_start')
  expect(wrapper.emitted('close')).toHaveLength(1)
})

it('sends nothing until Next, then lists covering credentials first with none chosen and their levels against the ask', async () => {
  const wrapper = create()
  await flushPromises()
  expect(wrapper.find('[data-testid=apply-questions]').exists()).toBe(true)
  expect(state.invoke.mock.calls.map((c) => c[0])).not.toContain('application_start')

  await wrapper.get('input[aria-label="applications.apply.email"]').setValue('asha@example.org')
  const next = wrapper.findAll('button').find((b) => b.text() === 'applications.apply.next')!
  await next.trigger('click')
  await flushPromises()

  expect(state.invoke).toHaveBeenCalledWith('application_start', { opportunityId: 'opp-1' })
  expect(wrapper.find('[data-testid=apply-choose]').exists()).toBe(true)
  const boxes = wrapper.findAll('input[type=checkbox]')
  expect(boxes).toHaveLength(2)
  expect(boxes.every((b) => !(b.element as HTMLInputElement).checked)).toBe(true)
  const blooms = wrapper.findAll('.bloom')
  expect(blooms).toHaveLength(1)
  expect(blooms[0]!.attributes()).toMatchObject({ 'data-earned': '3', 'data-aim': '4' })
  const text = wrapper.text()
  expect(text.indexOf('skill:rust')).toBeLessThan(text.indexOf('skill:go'))
  expect(text).toContain('applications.apply.applyWithout')
})

it('asks the listing\'s required questions, which arrive with the draft, before going on', async () => {
  const withQuestion = { ...detail(), questions: [{ id: 'why', label: 'Why this role?', kind: 'text', required: true, when: null }] }
  state.invoke.mockImplementation(async (command: string) => {
    if (command === 'org_grants') return { grants: [] }
    if (command === 'application_list') return []
    if (command === 'application_start' || command === 'application_save') return withQuestion
    return null
  })
  const wrapper = create()
  await flushPromises()
  await wrapper.get('input[aria-label="applications.apply.email"]').setValue('asha@example.org')
  const next = () => wrapper.findAll('button').find((b) => b.text() === 'applications.apply.next')!
  await next().trigger('click')
  await flushPromises()
  expect(wrapper.find('[data-testid=apply-questions]').exists()).toBe(true)
  expect(state.invoke.mock.calls.map((c) => c[0])).not.toContain('application_save')
  await wrapper.get('textarea[aria-label="Why this role?"]').setValue('Because')
  await next().trigger('click')
  await flushPromises()
  expect(state.invoke).toHaveBeenCalledWith('application_save', expect.objectContaining({
    form: expect.objectContaining({ answers: { why: 'Because' } }),
  }))
  expect(wrapper.find('[data-testid=apply-choose]').exists()).toBe(true)
})

it('notes an existing grant only when it names the listing\'s checked domain, never by name alone', async () => {
  const grant = (orgName: string, orgDomain: string) => ({ grantId: orgDomain, orgName, orgDomain, revokedAt: null })
  const run = async (opening: Opportunity, grants: unknown[]) => {
    state.invoke.mockImplementation(async (command: string) => {
      if (command === 'org_grants') return { grants, problems: [] }
      if (command === 'application_list') return []
      return null
    })
    const wrapper = mount(ApplySheet, { props: { open: true, opportunity: opening } })
    await flushPromises()
    return wrapper.find('[data-testid=apply-grant-note]').exists()
  }
  const verified = { ...opportunity, domain: 'Example.org', verification_level: 'domain_verified' } as Opportunity
  expect(await run(verified, [grant('Someone else', 'example.org')])).toBe(true)
  expect(await run(verified, [grant('Example Org', 'other.example')])).toBe(false)
  expect(await run({ ...verified, verification_level: 'unverified' } as Opportunity, [grant('Example Org', 'example.org')])).toBe(false)
  expect(await run(opportunity, [grant('Example Org', 'example.org')])).toBe(false)
})
