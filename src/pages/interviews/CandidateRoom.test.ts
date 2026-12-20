import { flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import CandidateRoom from './CandidateRoom.vue'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  query: {} as Record<string, string>,
  joinRoom: vi.fn(),
  leaveRoom: vi.fn(),
  listDevices: vi.fn(),
  push: vi.fn(),
  begin: vi.fn(),
  listen: vi.fn(),
  abandon: vi.fn(),
  send: vi.fn(),
  sent: vi.fn(),
}))
const unsent = ref<{ interviewId: string; cloud: string; sessionId: string } | null>(null)
const sendError = ref<string | null>(null)
// Booking reads answer for themselves, so they never take a queued room reply.
const booking = vi.hoisted(() => ({ roundFor: null as { application_id: string; round_id: string } | null }))
const own = (cmd: string): Promise<unknown> | null => {
  if (cmd === 'hiring_history') return Promise.resolve([])
  if (cmd === 'interview_round_for') return Promise.resolve(booking.roundFor)
  if (cmd === 'interview_agenda') return Promise.resolve({ round_id: 'round-1', total_minutes: 45, candidate_minutes: 10, items: [] })
  if (cmd === 'interview_schedule') return Promise.resolve({ application_id: 'app-1', cloud_origin: 'http://127.0.0.1:8787', organisation: 'Acme', rounds: [] })
  return null
}
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: (cmd: string, ...args: unknown[]) => own(cmd) ?? mocks.invoke(cmd, ...args) }) }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key, locale: { value: 'en' } }) }))
vi.mock('@/composables/useTutoringRoom', () => ({
  useTutoringRoom: () => ({ joinRoom: mocks.joinRoom, leaveRoom: mocks.leaveRoom, listDevices: mocks.listDevices }),
}))
vi.mock('@/composables/useInterviewCheck', () => ({
  useInterviewCheck: () => ({
    unsent, sendError, begin: mocks.begin, listen: mocks.listen, abandon: mocks.abandon, send: mocks.send, sent: mocks.sent,
  }),
}))
vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { id: 'int-1' }, query: mocks.query }),
  useRouter: () => ({ push: mocks.push }),
}))

const mountRoom = () => mount(CandidateRoom, {
  global: { mocks: { $t: (key: string, values?: Record<string, unknown>) => (values ? `${key} ${JSON.stringify(values)}` : key), $te: (key: string) => key === 'sentinel.flags.items.appSwitch.description' } },
})

beforeEach(() => {
  mocks.query = { cloud: 'http://127.0.0.1:8787' }
  vi.useFakeTimers()
  mocks.invoke.mockReset()
  mocks.joinRoom.mockReset().mockResolvedValue({ id: 'room-7' })
  mocks.listDevices.mockReset().mockResolvedValue({
    audio_inputs: [{ id: 'mic-1', name: 'Built-in Microphone', is_default: true }],
    audio_outputs: [],
    cameras: [{ index: 'Index(0)', name: 'MacBook Pro Camera' }, { index: 'Index(1)', name: 'iPhone Camera' }],
    selected_audio_input: null,
    selected_audio_output: null,
  })
  localStorage.clear()
  booking.roundFor = null
  mocks.push.mockReset()
  mocks.begin.mockReset().mockResolvedValue(undefined)
  mocks.listen.mockReset().mockResolvedValue(undefined)
  mocks.abandon.mockReset().mockResolvedValue(undefined)
  mocks.send.mockReset().mockResolvedValue(null)
  mocks.sent.mockReset().mockResolvedValue([])
  unsent.value = null
  sendError.value = null
})
afterEach(() => { vi.useRealTimers() })

describe('CandidateRoom', () => {
  it('resolves a notification route locally and rechecks authority before joining', async () => {
    mocks.query = {}
    mocks.invoke.mockResolvedValue({ ticket: 'old-ticket', directoryUrl: 'https://cloud.example', live: true })
    const wrapper = mountRoom(); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('hiring_interview_room', { directoryUrl: '', interviewId: 'int-1' })
    mocks.invoke.mockRejectedValueOnce(new Error('directory returned 409: room closed'))
    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.joinRoom).not.toHaveBeenCalled()
    expect(mocks.invoke).toHaveBeenLastCalledWith('hiring_interview_room', { directoryUrl: 'https://cloud.example', interviewId: 'int-1' })
    expect(wrapper.text()).toContain('409')
    wrapper.unmount()
  })

  it('waits for the panel, then joins the room it opened', async () => {
    mocks.invoke.mockResolvedValueOnce({ ticket: null, openedAt: null })
    const wrapper = mountRoom(); await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('hiring_interview_room', {
      directoryUrl: 'http://127.0.0.1:8787',
      interviewId: 'int-1',
    })
    expect(wrapper.text()).toContain('tutoring.interviewRoom.waiting')
    expect(wrapper.get('[data-testid=join-interview]').attributes('disabled')).toBeDefined()
    expect(wrapper.find('[data-testid=integrity-consent]').exists()).toBe(false)

    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: '2026-10-12T10:00:00Z' })
    await vi.advanceTimersByTimeAsync(5000)
    expect(wrapper.text()).toContain('tutoring.interviewRoom.ready')
    expect(mocks.joinRoom).not.toHaveBeenCalled()

    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.begin).not.toHaveBeenCalled()
    expect(mocks.joinRoom).toHaveBeenCalledWith('ticket-abc', undefined, undefined, null, null, null, { kind: 'interview_candidate', contextId: 'int-1', media: { camera: true, microphone: true } })
    expect(mocks.push).toHaveBeenCalledWith(`/interview-call/room-7?cloud=${encodeURIComponent('http://127.0.0.1:8787')}`)

    // No more asking once the room is known.
    const asked = mocks.invoke.mock.calls.length
    await vi.advanceTimersByTimeAsync(20_000)
    expect(mocks.invoke.mock.calls.length).toBe(asked)
  })

  it('carries the booked round into the call and keeps the transcript choice on this device', async () => {
    booking.roundFor = { application_id: 'app-1', round_id: 'round-1' }
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: '2026-10-12T10:00:00Z' })
    const wrapper = mountRoom(); await flushPromises()
    const box = wrapper.get<HTMLInputElement>('[data-testid=choice-transcript]')
    expect(box.element.checked).toBe(false)
    await box.setValue(true)
    expect(JSON.parse(localStorage.getItem('interview.transcribe.int-1') ?? 'null')).toMatchObject({ on: true })

    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.push).toHaveBeenCalledWith(`/interview-call/room-7?cloud=${encodeURIComponent('http://127.0.0.1:8787')}&application=app-1&round=round-1`)
    wrapper.unmount()

    const again = mountRoom(); await flushPromises()
    expect(again.get<HTMLInputElement>('[data-testid=choice-transcript]').element.checked).toBe(true)
    again.unmount()
  })

  it('shows why it cannot ask, and keeps trying', async () => {
    mocks.invoke.mockRejectedValueOnce(new Error('offline'))
    const wrapper = mountRoom(); await flushPromises()
    expect(wrapper.text()).toContain('offline')
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: null })
    await vi.advanceTimersByTimeAsync(5000)
    expect(wrapper.text()).not.toContain('offline')
  })

  it('asks the candidate to choose before joining when the organisation asked for the check', async () => {
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: null, integrityCheck: true })
    const wrapper = mountRoom(); await flushPromises()
    const consent = wrapper.get('[data-testid=integrity-consent]')
    expect(consent.text()).toContain('tutoring.interviewRoom.check.shared')
    expect(consent.text()).toContain('tutoring.interviewRoom.check.optional')
    // Nothing is preselected, so joining waits for an answer.
    expect((wrapper.get('[data-testid=check-run]').element as HTMLInputElement).checked).toBe(false)
    expect((wrapper.get('[data-testid=check-skip]').element as HTMLInputElement).checked).toBe(false)
    expect(wrapper.get('[data-testid=join-interview]').attributes('disabled')).toBeDefined()

    await wrapper.get('[data-testid=check-run]').setValue(true)
    expect((wrapper.get('[data-testid=check-camera]').element as HTMLInputElement).checked).toBe(false)
    await wrapper.get('[data-testid=check-camera]').setValue(true)
    // Voice checks are a separate choice, also off until chosen.
    expect((wrapper.get('[data-testid=check-microphone]').element as HTMLInputElement).checked).toBe(false)
    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.begin).toHaveBeenCalledWith({ interviewId: 'int-1', cloud: 'http://127.0.0.1:8787', camera: true, microphone: false })
    expect(mocks.begin.mock.invocationCallOrder[0]!).toBeLessThan(mocks.joinRoom.mock.invocationCallOrder[0]!)
    // Voice checks (when chosen) listen to the call's own stream, so after joining.
    expect(mocks.joinRoom.mock.invocationCallOrder[0]!).toBeLessThan(mocks.listen.mock.invocationCallOrder[0]!)
    expect(mocks.push).toHaveBeenCalledWith(`/interview-call/room-7?cloud=${encodeURIComponent('http://127.0.0.1:8787')}`)
  })

  it('leaves the room and stops the check when the candidate exits during voice setup', async () => {
    let finish!: () => void
    mocks.listen.mockImplementationOnce(() => new Promise<void>(resolve => { finish = resolve }))
    mocks.invoke.mockResolvedValue({ ticket: 'ticket', integrityCheck: true })
    const wrapper = mountRoom()
    await flushPromises()
    await wrapper.get('[data-testid=check-run]').setValue(true)
    await wrapper.get('[data-testid=join-interview]').trigger('click')
    await flushPromises()
    wrapper.unmount()
    finish()
    await flushPromises()
    expect(mocks.leaveRoom).toHaveBeenCalledTimes(1)
    expect(mocks.abandon).toHaveBeenCalledTimes(1)
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('passes the voice-check choice to the check', async () => {
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: null, integrityCheck: true })
    const wrapper = mountRoom(); await flushPromises()
    await wrapper.get('[data-testid=check-run]').setValue(true)
    await wrapper.get('[data-testid=check-microphone]').setValue(true)
    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.begin).toHaveBeenCalledWith({ interviewId: 'int-1', cloud: 'http://127.0.0.1:8787', camera: false, microphone: true })
  })

  it('joins without the check when the candidate says no', async () => {
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: null, integrityCheck: true })
    const wrapper = mountRoom(); await flushPromises()
    await wrapper.get('[data-testid=check-skip]').setValue(true)
    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.begin).not.toHaveBeenCalled()
    expect(mocks.joinRoom).toHaveBeenCalledWith('ticket-abc', undefined, undefined, null, null, null, { kind: 'interview_candidate', contextId: 'int-1', media: { camera: true, microphone: true } })
  })

  it('stops the check if the room cannot be joined', async () => {
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: null, integrityCheck: true })
    mocks.joinRoom.mockRejectedValueOnce(new Error('relay unreachable'))
    const wrapper = mountRoom(); await flushPromises()
    await wrapper.get('[data-testid=check-run]').setValue(true)
    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.abandon).toHaveBeenCalled()
    expect(wrapper.text()).toContain('relay unreachable')
    expect(mocks.push).not.toHaveBeenCalled()
  })

  it('shows exactly what was shared after the call', async () => {
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: null, integrityCheck: true })
    mocks.sent.mockResolvedValue([{
      integrity_session_id: 's-1', interview_id: 'int-1', organization: 'IFFTU', sent_at: '2026-10-12T10:40:00Z',
      report: {
        outcome: 'flagged', score: 71, started_at: 1_000, ended_at: 1_000 + 31 * 60, snapshots: 60,
        camera: false, camera_coverage: 0,
        flags: [{ flag: 'app_switch', severity: 'warning', count: 2 }],
        assurance_level: 'local', verification_rung: 'live',
      },
    }])
    const wrapper = mountRoom(); await flushPromises()
    expect(mocks.sent).toHaveBeenCalledWith('int-1')
    const card = wrapper.get('[data-testid=integrity-shared]')
    expect(card.text()).toContain('{"org":"IFFTU"}')
    expect(card.text()).toContain('tutoring.interviewRoom.check.flagged')
    expect(card.text()).toContain('71 / 100')
    expect(card.get('[data-testid=integrity-shared-rung]').text()).toBe('sentinel.trust.rung.live')
    expect(card.text()).toContain('{"minutes":31,"snapshots":60}')
    expect(card.text()).toContain('sentinel.flags.items.appSwitch.description × 2')
    expect(card.text()).toContain('tutoring.interviewRoom.check.cameraOff')
  })

  it('offers to send again when the result did not get through', async () => {
    mocks.invoke.mockResolvedValue({ ticket: null, openedAt: null, integrityCheck: true })
    unsent.value = { interviewId: 'int-1', cloud: 'http://127.0.0.1:8787', sessionId: 's-1' }
    sendError.value = 'Cloud unreachable'
    const wrapper = mountRoom(); await flushPromises()
    const box = wrapper.get('[data-testid=integrity-unsent]')
    expect(box.text()).toContain('Cloud unreachable')
    mocks.send.mockResolvedValueOnce({ integrity_session_id: 's-1' })
    await wrapper.get('[data-testid=integrity-retry]').trigger('click'); await flushPromises()
    expect(mocks.send).toHaveBeenCalled()
    expect(mocks.sent).toHaveBeenCalledTimes(2)
  })
  it('joins with the camera and microphone the candidate picked', async () => {
    mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', openedAt: '2026-10-12T10:00:00Z' })
    const wrapper = mountRoom(); await flushPromises()
    await wrapper.get('[data-testid=device-camera]').setValue('Index(1)')
    await wrapper.get('[data-testid=device-mic]').setValue('mic-1')
    await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
    expect(mocks.joinRoom).toHaveBeenCalledWith('ticket-abc', undefined, undefined, 'Index(1)', 'mic-1', null, { kind: 'interview_candidate', contextId: 'int-1', media: { camera: true, microphone: true } })
    expect(JSON.parse(localStorage.getItem('alexandria.call-devices') ?? '{}')).toEqual({ camera: 'Index(1)', mic: 'mic-1', speaker: null })
  })
})

it('auto-joins only after an answer, with the current lobby media choices', async () => {
  mocks.invoke.mockResolvedValue({ ticket: null, integrityCheck: true })
  const wrapper = mountRoom()
  await flushPromises()
  const automatic = wrapper.get('[data-testid=auto-join]')
  expect((automatic.element as HTMLInputElement).checked).toBe(false)
  await automatic.setValue(true)
  await wrapper.get('[data-testid=lobby-camera]').trigger('click')
  await wrapper.get('[data-testid=lobby-mic]').trigger('click')
  mocks.invoke.mockResolvedValue({ ticket: 'opened', integrityCheck: true })
  await vi.advanceTimersByTimeAsync(5000)
  expect(mocks.joinRoom).not.toHaveBeenCalled()
  await wrapper.get('[data-testid=check-skip]').setValue(true)
  await flushPromises()
  expect(mocks.joinRoom).toHaveBeenCalledExactlyOnceWith('opened', undefined, undefined, null, null, null,
    { kind: 'interview_candidate', contextId: 'int-1', media: { camera: false, microphone: false } })
  wrapper.unmount()
})

it('joins an opened room once when consent and auto-join are already set', async () => {
  mocks.invoke.mockResolvedValue({ ticket: null, integrityCheck: true })
  const wrapper = mountRoom()
  await flushPromises()
  await wrapper.get('[data-testid=check-skip]').setValue(true)
  await wrapper.get('[data-testid=auto-join]').setValue(true)
  await wrapper.get('[data-testid=lobby-camera]').trigger('click')
  await wrapper.get('[data-testid=device-mic]').setValue('mic-1')
  mocks.invoke.mockResolvedValue({ ticket: 'new-ticket', integrityCheck: true })
  await vi.advanceTimersByTimeAsync(15_000)
  expect(mocks.joinRoom).toHaveBeenCalledExactlyOnceWith('new-ticket', undefined, undefined, null, 'mic-1', null,
    { kind: 'interview_candidate', contextId: 'int-1', media: { camera: false, microphone: true } })
  wrapper.unmount()
})

it('releases a preview granted after the candidate has left the lobby', async () => {
  let grant!: (value: MediaStream) => void
  const getUserMedia = vi.fn(() => new Promise<MediaStream>(resolve => { grant = resolve }))
  const original = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices')
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: { getUserMedia } })
  try {
    mocks.invoke.mockResolvedValue({ ticket: null })
    const wrapper = mountRoom()
    await flushPromises()
    expect(getUserMedia).not.toHaveBeenCalled()
    await wrapper.get('[data-testid=lobby-preview]').findAll('button')
      .find(button => button.text() === 'tutoring.lobby.preview')!.trigger('click')
    wrapper.unmount()
    const stop = vi.fn()
    grant({ getTracks: () => [{ stop }] } as unknown as MediaStream)
    await flushPromises()
    expect(stop).toHaveBeenCalledOnce()
  } finally {
    if (original) Object.defineProperty(navigator, 'mediaDevices', original)
    else Reflect.deleteProperty(navigator, 'mediaDevices')
  }
})

it('sends the candidate’s own choices from the lobby once in the call', async () => {
  mocks.invoke.mockResolvedValue({ ticket: 'ticket-abc', integrityCheck: true })
  const wrapper = mountRoom()
  await flushPromises()
  // The transcript choice is the candidate's too, off until they tick it.
  const transcript = wrapper.get('[data-testid=choice-transcript]')
  expect((transcript.element as HTMLInputElement).checked).toBe(false)
  await transcript.setValue(true)
  await wrapper.get('[data-testid=check-run]').setValue(true)
  await wrapper.get('[data-testid=check-microphone]').setValue(true)
  await wrapper.get('[data-testid=join-interview]').trigger('click'); await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('tutoring_send_interview_consent', {
    subject: 'candidate', choices: { transcript: true, integrity: true, camera: false, voice: true },
  })
  const sent = mocks.invoke.mock.calls.findIndex(([cmd]) => cmd === 'tutoring_send_interview_consent')
  expect(mocks.joinRoom.mock.invocationCallOrder[0]!).toBeLessThan(mocks.invoke.mock.invocationCallOrder[sent]!)
  wrapper.unmount()
})

it('auto-joins only once the candidate’s choices are answered, and sends those choices', async () => {
  mocks.invoke.mockResolvedValue({ ticket: null, integrityCheck: true })
  const wrapper = mountRoom()
  await flushPromises()
  await wrapper.get('[data-testid=auto-join]').setValue(true)
  mocks.invoke.mockResolvedValue({ ticket: 'opened', integrityCheck: true })
  await vi.advanceTimersByTimeAsync(5000)
  expect(mocks.joinRoom).not.toHaveBeenCalled()
  expect(mocks.invoke).not.toHaveBeenCalledWith('tutoring_send_interview_consent', expect.anything())
  await wrapper.get('[data-testid=check-skip]').setValue(true)
  await flushPromises()
  expect(mocks.joinRoom).toHaveBeenCalledOnce()
  expect(mocks.invoke).toHaveBeenCalledWith('tutoring_send_interview_consent', {
    subject: 'candidate', choices: { transcript: false, integrity: false, camera: false, voice: false },
  })
  wrapper.unmount()
})
