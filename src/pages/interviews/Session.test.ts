import { flushPromises, shallowMount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import { createI18n } from 'vue-i18n'
import Session from './Session.vue'
import { AppButton, ConfirmDialog } from '@/components/ui'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(), lock: null as (() => void) | null, ios: false, routeLeave: vi.fn(), routeUpdate: vi.fn(),
}))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: (callback: () => void) => { mocks.lock = callback } }))
vi.mock('@/composables/useAuth', () => ({ useAuth: () => ({ stakeAddress: null }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => undefined) }))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { id: 'seat' }, path: '/panel/seat', query: {} }),
  useRouter: () => ({ push: vi.fn() }),
  onBeforeRouteLeave: mocks.routeLeave,
  onBeforeRouteUpdate: mocks.routeUpdate,
}))
vi.mock('@/composables/usePlatform', async importOriginal => ({
  ...await importOriginal<typeof import('@/composables/usePlatform')>(),
  usePlatform: () => ({ isIOS: mocks.ios, isMobilePlatform: mocks.ios }),
}))

afterEach(() => { mocks.lock?.(); vi.useRealTimers(); mocks.invoke.mockReset(); mocks.ios = false; mocks.routeLeave.mockClear(); mocks.routeUpdate.mockClear() })

it('disposes a losing local publication and joins the authoritative winner after 409', async () => {
  vi.useFakeTimers()
  const bundle = { session: { id: 'seat', title: 'Panel', status: 'draft', sentinel_enabled: false }, participants: [], notes: [], transcript: [], followups: [], criteria: [] }
  const panel = { interviewId: 'interview', status: 'accepted', organization: 'Org', panel: [], criteria: [], candidate: { did: 'candidate' }, candidateEvidence: [], room: { ticket: null, openingId: 'old-opening', live: false } }
  const winner = { ...panel, room: { ticket: 'winner-ticket', openingId: 'winner-opening', live: true } }
  let contested = false
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'interview_get' || command === 'interview_set_status') return bundle
    if (command === 'interview_panel_status') return contested ? winner : panel
    if (command === 'tutoring_status') return null
    if (command === 'tutoring_list_devices') return { audio_inputs: [], audio_outputs: [], cameras: [] }
    if (command === 'tutoring_create_room') return { id: 'loser', ticket: 'loser-ticket' }
    if (command === 'tutoring_join_room') return { id: 'joined', ticket: 'winner-ticket' }
    if (command === 'interview_panel_set_room') {
      if (args?.ticket === 'loser-ticket') { contested = true; throw new Error('directory returned 409: newer opening') }
      return winner
    }
    return undefined
  })
  const wrapper = shallowMount(Session, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: {} }, missingWarn: false, fallbackWarn: false })],
    stubs: { AppButton: false, InterviewLobby: false },
  } })
  await flushPromises()
  const start = wrapper.findAllComponents(AppButton).find(button => button.text() === 'interviews.session.start')
  expect(start).toBeDefined()
  await start!.trigger('click'); await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('tutoring_leave_room')
  expect(mocks.invoke).toHaveBeenCalledWith('tutoring_join_room', expect.objectContaining({ ticket: 'winner-ticket' }))
  expect(mocks.invoke).toHaveBeenCalledWith('interview_panel_set_room', expect.objectContaining({ sessionId: 'seat', roomSessionId: 'joined', openingId: 'winner-opening' }))
  const leave = mocks.invoke.mock.calls.findIndex(([cmd]) => cmd === 'tutoring_leave_room')
  const join = mocks.invoke.mock.calls.findIndex(([cmd]) => cmd === 'tutoring_join_room')
  expect(leave).toBeLessThan(join)
  expect(mocks.invoke).toHaveBeenCalledWith('interview_panel_set_room', expect.objectContaining({ roomSessionId: 'loser', openingId: null, previousOpeningId: 'old-opening' }))
  const leaves = mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'tutoring_leave_room').length
  wrapper.unmount()
  expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'tutoring_leave_room')).toHaveLength(leaves)
})

it('does not replace an unreachable room while another panelist remains live', async () => {
  vi.useFakeTimers()
  const bundle = { session: { id: 'seat', title: 'Panel', status: 'draft', sentinel_enabled: false }, participants: [], notes: [], transcript: [], followups: [], criteria: [] }
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'interview_get') return bundle
    if (command === 'interview_panel_status') return { status: 'accepted', panel: [], candidate: {}, candidateEvidence: [], room: { ticket: 'still-live', openingId: 'current', live: true } }
    if (command === 'tutoring_status') return null
    if (command === 'tutoring_list_devices') return { audio_inputs: [], audio_outputs: [], cameras: [] }
    if (command === 'tutoring_join_room') throw new Error('SESSION_UNAVAILABLE: temporarily unreachable')
    return undefined
  })
  const wrapper = shallowMount(Session, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: {} }, missingWarn: false, fallbackWarn: false })],
    stubs: { AppButton: false, InterviewLobby: false },
  } })
  await flushPromises()
  const start = wrapper.findAllComponents(AppButton).find(button => button.text() === 'interviews.session.start')
  await start!.trigger('click'); await flushPromises()
  expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'tutoring_create_room')).toBe(false)
  expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'interview_panel_set_room')).toBe(false)
  expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'interview_panel_status')).toHaveLength(3)
  wrapper.unmount()
})

it('asks a suggested follow-up through the call and turns a live signal on its answer into an authored follow-up', async () => {
  const handlers = new Map<string, (event: { payload: unknown }) => void>()
  const { listen } = await import('@tauri-apps/api/event')
  vi.mocked(listen).mockImplementation(async (name, handler) => {
    handlers.set(name, handler as (event: { payload: unknown }) => void)
    return () => undefined
  })
  const followup = { id: 'f1', session_id: 'seat', source_segment_id: null, criterion_id: 'c1', question: 'Which part would fail first?', reason: 'Authored', status: 'suggested', created_at: '' }
  const bundle = {
    session: { id: 'seat', title: 'Panel', status: 'live', sentinel_enabled: false, started_at: null },
    participants: [], notes: [], transcript: [], followups: [followup],
    criteria: [{ id: 'c1', session_id: 'seat', label: 'Design', position: 0, status: 'not_covered', notes: null, follow_ups: ['Which part would fail first?'] }],
  }
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'interview_get') return bundle
    if (command === 'interview_panel_status') return null
    if (command === 'tutoring_status') return null
    if (command === 'tutoring_list_devices') return { audio_inputs: [], audio_outputs: [], cameras: [] }
    if (command === 'tutoring_list_sessions') return []
    if (command === 'interview_followups_for_signal') return [followup]
    return undefined
  })
  const wrapper = shallowMount(Session, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: {} }, missingWarn: false, fallbackWarn: false })],
    stubs: { AppButton: false, CallShell: false, LiveSessionControls: false },
  } })
  await flushPromises()
  const guide = wrapper.findAll('button').find(button => button.text() === 'interviews.shell.panel.guide')
  await guide!.trigger('click')
  const ask = wrapper.findAllComponents(AppButton).find(button => button.text() === 'interviews.session.askNow')
  expect(ask).toBeDefined()
  await ask!.trigger('click'); await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('tutoring_send_interview_signal', { signal: { question: { question_id: 'f1' } } })
  expect(mocks.invoke).toHaveBeenCalledWith('interview_set_followup_status', { id: 'f1', status: 'asked' })

  handlers.get('tutoring:interview-signal')!({ payload: {
    sender: 'candidate-node', sender_name: 'Candidate', timestamp: Date.now(),
    signal: { answer: { question_id: 'f1', latency_ms: 5_200, baseline_ms: 900, gaze_down_before: false, second_voice_before: false } },
  } })
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('interview_followups_for_signal', { sessionId: 'seat', criterionId: 'c1', signal: 'relay_lag' })
  // An answer with nothing unusual suggests nothing.
  const asked = mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'interview_followups_for_signal').length
  handlers.get('tutoring:interview-signal')!({ payload: {
    sender: 'candidate-node', sender_name: 'Candidate', timestamp: Date.now(),
    signal: { answer: { question_id: 'q2', latency_ms: 1_000, baseline_ms: 900, gaze_down_before: false, second_voice_before: false } },
  } })
  await flushPromises()
  expect(mocks.invoke.mock.calls.filter(([cmd]) => cmd === 'interview_followups_for_signal')).toHaveLength(asked)
  wrapper.unmount()
})

it('places the reason Start is waiting before the Prepare section', async () => {
  const bundle = {
    session: { id: 'seat', title: 'Design interview', status: 'draft', duration_minutes: 45 },
    participants: [{ id: 'p1', display_name: 'Jordan', role: 'candidate', consented_at: null }],
    notes: [], transcript: [], followups: [], criteria: [],
  }
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'interview_get') return bundle
    if (command === 'tutoring_list_devices') return { cameras: [], audio_inputs: [], audio_outputs: [] }
    return null
  })
  const wrapper = shallowMount(Session, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: {} }, missingWarn: false, fallbackWarn: false })],
    stubs: { AppButton: false, InterviewLobby: false },
  } })
  await flushPromises()
  const start = wrapper.get('[data-testid=start-interview]')
  expect(start.attributes('disabled')).toBeDefined()
  expect(wrapper.get('#start-reason').text()).toContain('tutoring.lobby.waitingChoices')
  expect(start.element.compareDocumentPosition(wrapper.get('[data-testid=prepare]').element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  wrapper.unmount()
})

// ── Each person's choices on their own device ───────────────────────

const answered = { consent_audio_recording: false, consent_video_recording: false, revoked_at: null }
function seatPeople() {
  return [
    { id: 'p1', display_name: 'Priya Raman', role: 'interviewer', member_id: 'panelist-1', this_device: true, peer_id: null,
      consent_transcription: true, consent_sentinel: false, consent_camera: false, consent_voice: false,
      consented_at: '2026-12-05T09:00:00Z', consent_source: 'own_device', ...answered },
    { id: 'p2', display_name: 'Amara Okafor', role: 'interviewer', member_id: 'panelist-2', this_device: false, peer_id: 'node-a',
      consent_transcription: false, consent_sentinel: false, consent_camera: false, consent_voice: false,
      consented_at: '2026-12-05T09:01:00Z', consent_source: 'own_device', ...answered },
    { id: 'p3', display_name: 'Jordan Ellis', role: 'candidate', member_id: null, this_device: false, peer_id: null,
      consent_transcription: false, consent_sentinel: false, consent_camera: false, consent_voice: false,
      consented_at: null, consent_source: null, ...answered },
  ]
}

function mountSeat(people: ReturnType<typeof seatPeople>, extra: (command: string, args?: Record<string, unknown>) => unknown = () => undefined) {
  const bundle = { session: { id: 'seat', title: 'Panel', status: 'draft', duration_minutes: 45, sentinel_enabled: false }, participants: people, notes: [], transcript: [], followups: [], criteria: [] }
  const panel = { interviewId: 'interview', status: 'accepted', organization: 'Org', panel: [], criteria: [], candidate: { did: 'candidate' }, candidateEvidence: [], room: { ticket: null, openingId: null, live: false } }
  mocks.invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    const answer = extra(command, args)
    if (answer !== undefined) return answer
    if (command === 'interview_get') return bundle
    if (command === 'interview_panel_status') return panel
    if (command === 'tutoring_list_devices') return { audio_inputs: [], audio_outputs: [], cameras: [] }
    return null
  })
  return shallowMount(Session, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: {} }, missingWarn: false, fallbackWarn: false })],
    stubs: { AppButton: false, InterviewLobby: false, InterviewConsentRows: false },
  } })
}

it('shows the host each participant as answered, declined or not answered yet, and never answers for a remote one', async () => {
  const wrapper = mountSeat(seatPeople())
  await flushPromises()
  const rows = wrapper.findAll('[data-testid=consent-row]')
  expect(rows).toHaveLength(3)
  const [priya, amara, jordan] = rows
  expect(priya!.text()).toContain('interviews.consent.state.on')
  expect(amara!.text()).toContain('interviews.consent.state.declined')
  expect(jordan!.text()).toContain('interviews.consent.state.unanswered')
  expect(jordan!.text()).not.toContain('interviews.consent.state.declined')
  // Only this device's own seat has a control; remote people answer on their own devices.
  expect(priya!.findAll('button')).toHaveLength(1)
  expect(amara!.findAll('button')).toHaveLength(0)
  expect(jordan!.findAll('button')).toHaveLength(0)
  // Start follows the interviewer's own choices; the reason names who is outstanding.
  const start = wrapper.get('[data-testid=start-interview]')
  expect(start.attributes('disabled')).toBeUndefined()
  expect(wrapper.get('#start-reason').text()).toContain('Jordan Ellis')
  expect(wrapper.get('#start-reason').text()).not.toContain('Amara Okafor')
  wrapper.unmount()
})

it('keeps Start off until the interviewer has made their own choices', async () => {
  const people = seatPeople()
  Object.assign(people[0]!, { consented_at: null, consent_source: null, consent_transcription: false })
  const wrapper = mountSeat(people)
  await flushPromises()
  expect(wrapper.get('[data-testid=start-interview]').attributes('disabled')).toBeDefined()
  expect(wrapper.get('#start-reason').text()).toContain('interviews.consent.ownFirst')
  wrapper.unmount()
})

it('records a choice that arrives from a participant’s own device against that participant only', async () => {
  const handlers = new Map<string, (event: { payload: unknown }) => void>()
  const { listen } = await import('@tauri-apps/api/event')
  vi.mocked(listen).mockImplementation(async (name, handler) => {
    handlers.set(name, handler as (event: { payload: unknown }) => void)
    return () => undefined
  })
  const people = seatPeople()
  const wrapper = mountSeat(people, (command, args) => command === 'interview_receive_consent'
    ? { ...people[2]!, peer_id: args?.sender, consent_transcription: true, consented_at: '2026-12-05T09:05:00Z', consent_source: 'own_device' }
    : undefined)
  await flushPromises()
  handlers.get('tutoring:interview-consent')!({ payload: {
    sender: 'node-j', sender_name: 'Jordan Ellis', subject: 'candidate', timestamp: 5,
    choices: { transcript: true, integrity: false, camera: false, voice: false },
  } })
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('interview_receive_consent', { sessionId: 'seat', sender: 'node-j' })
  const rows = wrapper.findAll('[data-testid=consent-row]')
  expect(rows[2]!.text()).not.toContain('interviews.consent.state.unanswered')
  expect(rows[1]!.text()).toContain('interviews.consent.state.declined')
  expect(wrapper.find('#start-reason').exists()).toBe(false)
  wrapper.unmount()
})

it('keeps an active iOS panel call in its room and offers the end confirmation', async () => {
  mocks.ios = true
  const bundle = {
    session: { id: 'seat', title: 'Panel', status: 'live', sentinel_enabled: false, tutoring_session_id: 'room' },
    participants: [], notes: [], transcript: [], followups: [], criteria: [],
  }
  mocks.invoke.mockImplementation(async (command: string) => {
    if (command === 'interview_get') return bundle
    if (command === 'tutoring_status') return { session_id: 'room', peers: [] }
    if (command === 'tutoring_list_sessions') return []
    return null
  })
  const page = shallowMount(Session, { global: {
    plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: {} }, missingWarn: false, fallbackWarn: false })],
  } })
  try {
    await flushPromises()
    const confirm = page.findAllComponents(ConfirmDialog).find(dialog => dialog.props('title') === 'interviews.shell.confirmEnd')
    expect(confirm?.props('open')).toBe(false)
    expect(mocks.routeLeave.mock.calls[0]?.[0]()).toBe(false)
    await flushPromises()
    expect(confirm?.props('open')).toBe(true)
    confirm?.vm.$emit('cancel')
    await flushPromises()
    expect(confirm?.props('open')).toBe(false)
    const update = mocks.routeUpdate.mock.calls[0]?.[0]
    expect(update({ params: { id: 'other-seat' } }, { params: { id: 'seat' } })).toBe(false)
    expect(mocks.invoke).not.toHaveBeenCalledWith('tutoring_leave_room')
  } finally {
    page.unmount()
  }
})
