import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import interviews from '@/locales/en/interviews.json'
import type { InterviewSentScorecard } from '@/types'
import Review from './Review.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  back: vi.fn(),
  route: { params: { id: 'local-1' }, path: '/panel/local-1/review' },
}))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({
  useRoute: () => mocks.route,
  useRouter: () => ({ push: mocks.push, back: mocks.back }),
}))

const baseBundle = {
  session: {
    id: 'local-1', title: 'Engineering Manager · Demo Learner', objective: 'IFFTU interview', role_assessment_id: null,
    tutoring_session_id: null, status: 'completed', duration_minutes: 45, retention_days: 30, record_audio: false,
    record_video: false, sentinel_enabled: false, integrity_session_id: null, summary: 'Draft', conclusion: null,
    created_at: '2026-10-12T00:00:00Z', started_at: null, ended_at: null, expires_at: '2026-11-11T00:00:00Z',
  },
  participants: [],
  criteria: [
    { id: 'c1', session_id: 'local-1', label: 'Communication', position: 0, status: 'covered' as const, notes: null, follow_ups: [] },
    { id: 'c2', session_id: 'local-1', label: 'Technical depth', position: 1, status: 'partial' as const, notes: null, follow_ups: [] },
  ],
  transcript: [],
  notes: [{ id: 'n1', session_id: 'local-1', text: 'Asked about trade-offs.', is_private: true, created_at: '2026-10-12T00:10:00Z', updated_at: '2026-10-12T00:10:00Z' }],
  followups: [],
}

const panel = {
  interviewId: 'int-1', organization: 'IFFTU', orgDomain: 'alexandria.ifftu.dev', roleLabel: 'Engineering Manager',
  status: 'accepted', chosenSlot: null, candidate: { did: 'did:peer:4zQm', displayName: 'Demo Learner' },
  criteria: ['Communication', 'Technical depth'], me: { id: 'p1', name: 'Asha' }, panel: [{ id: 'p1', name: 'Asha' }],
  room: { ticket: null, openingId: null, eventId: null, openedAt: null, expiresAt: null, live: false },
  candidateEvidence: [],
  integrity: null,
}

interface ArmOptions {
  isPanel: boolean
  sentScorecard?: InterviewSentScorecard | null
  statusPending?: boolean
  sentAt?: string
}

function arm(options: ArmOptions) {
  let storedScorecard: InterviewSentScorecard | null = options.sentScorecard ?? null
  let sendCount = 0
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'interview_get') {
      return {
        ...baseBundle,
        panel_seat: options.isPanel
          ? { organization: 'IFFTU', sent_scorecard: storedScorecard }
          : null,
      }
    }
    if (command === 'interview_panel_status') {
      if (options.statusPending) return new Promise(() => {})
      if (options.isPanel) return panel
      throw new Error('this interview is not linked to an organisation\'s panel')
    }
    if (command === 'interview_panel_scorecard') {
      sendCount++
      const sent: InterviewSentScorecard = {
        ratings: ((args?.ratings ?? []) as { criterion: string; rating: number | null }[]).map(item => ({
          ...item, coverage: baseBundle.criteria.find(row => row.label === item.criterion)?.status ?? 'not_covered',
        })),
        recommendation: (args?.recommendation as InterviewSentScorecard['recommendation']) ?? 'yes',
        notes: String(args?.notes ?? '').trim(),
        sent_at: sendCount === 1 ? (options.sentAt ?? '2026-12-05T14:02:00Z') : '2026-12-05T14:30:00Z',
      }
      storedScorecard = sent
      return sent
    }
    throw new Error(command)
  })
}

const mountReview = () => mount(Review, {
  global: {
    plugins: [createI18n({
      legacy: false,
      locale: 'en',
      messages: { en: { interviews } },
      missingWarn: false,
      fallbackWarn: false,
    })],
  },
})

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.push.mockReset()
  mocks.back.mockReset()
  mocks.route.params = { id: 'local-1' }
  mocks.route.path = '/panel/local-1/review'
  window.history.replaceState(null, '')
})

describe('Review scorecard', () => {
  it('opens on the Scorecard tab and sends ratings, recommendation and notes for a panel seat', async () => {
    arm({ isPanel: true })
    const wrapper = mountReview()
    await flushPromises()

    const primaryTabs = wrapper.get('[role="tablist"]').findAll('[role="tab"]')
    expect(primaryTabs[0]!.text()).toContain('Scorecard')
    expect(primaryTabs[0]!.attributes('aria-selected')).toBe('true')

    const card = wrapper.get('[data-testid="scorecard"]')
    const sendButton = card.get('[data-testid="scorecard-send"]')
    expect(sendButton.attributes('disabled')).toBeDefined()

    const commGroup = card.get('[role="group"][aria-label="Rating for Communication"]')
    await commGroup.findAll('button')[3]!.trigger('click')
    await card.get('[role="radio"][aria-label="Yes"]').trigger('click')
    await card.get('textarea').setValue('Clear and specific.')
    await sendButton.trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('interview_panel_scorecard', {
      sessionId: 'local-1',
      ratings: [
        { criterion: 'Communication', rating: 4 },
        { criterion: 'Technical depth', rating: null },
      ],
      recommendation: 'yes',
      notes: 'Clear and specific.',
    })
    expect(card.text()).toContain('Sent at')
    expect(card.text()).toContain('Edit and send again')
  })

  it('opens on Summary with no scorecard for a local interview', async () => {
    mocks.route.path = '/interviews/local-1/review'
    arm({ isPanel: false })
    const wrapper = mountReview()
    await flushPromises()

    const primaryTabs = wrapper.get('[role="tablist"]').findAll('[role="tab"]')
    expect(primaryTabs.map(tab => tab.text())).not.toContain('Scorecard')
    expect(primaryTabs[0]!.text()).toContain('Summary')
    expect(primaryTabs[0]!.attributes('aria-selected')).toBe('true')
    expect(wrapper.find('[data-testid="scorecard"]').exists()).toBe(false)
  })

  it('clears a chosen rating back to Not rated', async () => {
    arm({ isPanel: true })
    const wrapper = mountReview()
    await flushPromises()

    const card = wrapper.get('[data-testid="scorecard"]')
    const commRow = card.findAll('[data-testid="criterion-row"]')[0]!
    expect(commRow.text()).toContain('Not rated')

    const rating4 = commRow.findAll('[role="group"] button')[3]!
    await rating4.trigger('click')
    expect(rating4.attributes('aria-pressed')).toBe('true')

    // Tapping the active segment again clears it back to Not rated.
    await rating4.trigger('click')
    expect(rating4.attributes('aria-pressed')).toBe('false')
    expect(commRow.text()).toContain('Not rated')

    await card.get('[role="radio"][aria-label="Yes"]').trigger('click')
    await card.get('[data-testid="scorecard-send"]').trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('interview_panel_scorecard', {
      sessionId: 'local-1',
      ratings: [
        { criterion: 'Communication', rating: null },
        { criterion: 'Technical depth', rating: null },
      ],
      recommendation: 'yes',
      notes: '',
    })
  })

  it('keeps showing Sent at and Edit and send again after remounting, including offline', async () => {
    const options = { isPanel: true, statusPending: false }
    arm(options)
    const firstMount = mountReview()
    await flushPromises()

    const firstCard = firstMount.get('[data-testid="scorecard"]')
    await firstCard.get('[role="group"][aria-label="Rating for Communication"]').findAll('button')[2]!.trigger('click')
    await firstCard.get('[role="radio"][aria-label="Strong yes"]').trigger('click')
    await firstCard.get('textarea').setValue('Strong ownership.')
    await firstCard.get('[data-testid="scorecard-send"]').trigger('click')
    await flushPromises()
    firstMount.unmount()

    // Cloud status is still connecting. The last accepted scorecard is local.
    options.statusPending = true
    const secondMount = mountReview()
    await flushPromises()

    const secondCard = secondMount.get('[data-testid="scorecard"]')
    expect(secondCard.text()).toContain('Sent at')
    const editAgain = secondCard.get('[data-testid="scorecard-edit-again"]')
    expect(editAgain.text()).toContain('Edit and send again')

    await editAgain.trigger('click')
    await secondCard.get('[role="radio"][aria-label="No"]').trigger('click')
    await secondCard.get('[data-testid="scorecard-send"]').trigger('click')
    await flushPromises()

    expect(mocks.invoke).toHaveBeenCalledWith('interview_panel_scorecard', expect.objectContaining({
      sessionId: 'local-1',
      recommendation: 'no',
    }))
    expect(secondCard.text()).toContain('Sent at')
    expect(secondCard.text()).toContain('Edit and send again')
  })

  it('supports keyboard navigation across review tabs', async () => {
    arm({ isPanel: true })
    const wrapper = mountReview()
    await flushPromises()

    const primaryTablist = wrapper.get('[role="tablist"]')
    const tabs = primaryTablist.findAll('[role="tab"]')
    expect(tabs.filter(tab => tab.attributes('aria-selected') === 'true')).toHaveLength(1)
    expect(tabs[0]!.attributes('aria-selected')).toBe('true')

    await tabs[0]!.trigger('keydown', { key: 'ArrowRight' })
    expect(tabs[0]!.attributes('aria-selected')).toBe('false')
    expect(tabs[1]!.attributes('aria-selected')).toBe('true')
  })

  it('renders a loading skeleton, a not-found state with a way back, and returns panel back to the previous page', async () => {
    let resolveInterview!: (value: unknown) => void
    mocks.invoke.mockImplementation((command: string) => {
      if (command === 'interview_get') return new Promise(resolve => { resolveInterview = resolve })
      return Promise.reject(new Error(command))
    })

    const wrapper = mountReview()
    expect(wrapper.find('[data-testid="review-loading"]').exists()).toBe(true)

    resolveInterview(null)
    await flushPromises()

    expect(wrapper.find('[data-testid="review-not-found"]').exists()).toBe(true)
    window.history.replaceState({ back: '/interviews' }, '')
    await wrapper.get('[data-testid="review-not-found"] button').trigger('click')
    expect(mocks.back).toHaveBeenCalledTimes(1)
  })
})
