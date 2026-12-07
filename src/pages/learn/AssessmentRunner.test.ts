import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import AssessmentRunner from './AssessmentRunner.vue'
import type { AttemptRoleTarget, GradeResult, RequestAttemptTarget, SelectedProfile, ServedProbe, StartedAttempt, SubmittedAnswer } from '@/types'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  start: vi.fn<(enrollment: string | null, camera?: boolean, purpose?: string, options?: { roleAssessmentId?: string | null }) => Promise<void>>(),
  setCameraOptedIn: vi.fn<(on: boolean) => void>(),
  reportCameraDevice: vi.fn<(label: string | null) => void>(),
  openRoles: vi.fn<(skill: string) => Promise<AttemptRoleTarget[]>>(),
  stop: vi.fn<() => Promise<string | undefined>>(),
  startAttempt: vi.fn<(skill: string, session: string, role: string | null, llmProbeConsent: boolean) => Promise<StartedAttempt>>(),
  submitAnswers: vi.fn<(attempt: string, answers: SubmittedAnswer[]) => Promise<void>>(),
  saveDraft: vi.fn<(attempt: string, answers: SubmittedAnswer[]) => Promise<void>>(),
  grade: vi.fn<(attempt: string, answers: SubmittedAnswer[]) => Promise<GradeResult>>(),
  startProbes: vi.fn<(attempt: string) => Promise<ServedProbe[]>>(),
  renderProbe: vi.fn<(probe: string) => Promise<ServedProbe>>(),
  answerProbe: vi.fn(),
  finishProbes: vi.fn(),
  active: { value: false },
  suspended: { value: false },
  trustProfile: { value: null as SelectedProfile | null },
  push: vi.fn(),
  go: vi.fn(),
  query: {} as Record<string, string>,
  present: vi.fn<(item: string, meta: { chars: number; difficulty: number | null; input: string }) => void>(),
  input: vi.fn<(item: string, event: { changesAnswer: boolean }) => void>(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))

vi.mock('vue-router', () => ({
  useRoute: () => ({ params: { skillId: 'skill_test' }, query: mocks.query }),
  useRouter: () => ({ push: mocks.push, go: mocks.go }),
}))
vi.mock('@/composables/useSentinel', () => ({
  useSentinel: () => ({
    start: mocks.start,
    stop: mocks.stop,
    isActive: mocks.active,
    suspended: mocks.suspended,
    integrityScore: { value: 1 },
    getSessionId: () => mocks.active.value ? 'session-1' : null,
    setCameraOptedIn: mocks.setCameraOptedIn,
    reportCameraDevice: mocks.reportCameraDevice,
    verifyFace: () => ({ present: true, count: 1, consistency: 1 }),
    scoreGaze: async () => null,
    responses: { present: mocks.present, input: mocks.input, cue: vi.fn() },
    trustProfile: mocks.trustProfile,
  }),
}))
vi.mock('@/composables/useAssessment', () => ({
  useAssessment: () => ({
    openRoles: mocks.openRoles, startAttempt: mocks.startAttempt, saveDraft: mocks.saveDraft, submitAnswers: mocks.submitAnswers, grade: mocks.grade,
    startProbes: mocks.startProbes, renderProbe: mocks.renderProbe, answerProbe: mocks.answerProbe, finishProbes: mocks.finishProbes,
  }),
}))
vi.mock('@/composables/useDiagnostics', () => ({
  useDiagnostics: () => ({ registerEntryPreparation: () => () => undefined }),
}))
vi.mock('@/components/ui', async () => ({
  AppButton: (await import('@/components/ui/AppButton.vue')).default,
}))

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(res => { resolve = res })
  return { promise, resolve }
}

const attempt: StartedAttempt = {
  attempt_id: 'attempt-1', skill_id: 'skill_test', pass_threshold: 0.7,
  questions: [{ id: 'question-1', prompt: 'Question', options: ['One', 'Two'], multiple: true, difficulty: 2 }],
  draft_answers: [],
  policy_floor: { required: null, profile: 'core', satisfied: true, missing: [] },
}
const result: GradeResult = { score: 0.5, passed: false, credential_id: null }
const mounted: ReturnType<typeof mount>[] = []

function render() {
  const wrapper = mount(AssessmentRunner, { global: { mocks: { $t: (key: string) => key } } })
  mounted.push(wrapper)
  return wrapper
}

beforeEach(() => {
  vi.clearAllMocks()
  mocks.invoke.mockReset().mockImplementation(async (command: string) => command === 'guardian_preview_assessment_disclosure' ? [] : null)
  mocks.query = {}
  mocks.active.value = false
  mocks.suspended.value = false
  mocks.trustProfile.value = null
  mocks.start.mockReset().mockImplementation(async () => { mocks.active.value = true })
  mocks.stop.mockReset().mockImplementation(async () => { mocks.active.value = false; return 'session-1' })
  mocks.openRoles.mockReset().mockResolvedValue([])
  mocks.startAttempt.mockReset().mockResolvedValue(attempt)
  mocks.grade.mockReset().mockResolvedValue(result)
  mocks.startProbes.mockReset().mockResolvedValue([])
  mocks.finishProbes.mockReset().mockResolvedValue({})
})

afterEach(async () => {
  for (const wrapper of mounted.splice(0)) wrapper.unmount()
  await flushPromises()
  vi.restoreAllMocks()
})

describe('standalone assessment monitoring', () => {
  it('recovers a finalized submission without starting another monitoring session', async () => {
    mocks.invoke.mockResolvedValueOnce({ score: 1, passed: true, credential_id: 'credential-1' })
    const wrapper = render()
    await flushPromises()
    expect(wrapper.text()).toContain('learn.assessment.passed')
    expect(mocks.start).not.toHaveBeenCalled()
    expect(mocks.startAttempt).not.toHaveBeenCalled()
  })

  it('runs follow-up probes after submission and before monitoring stops', async () => {
    const order: string[] = []
    mocks.submitAnswers.mockImplementation(async () => { order.push('submit') })
    mocks.startProbes.mockImplementation(async () => {
      order.push(`probes:${mocks.active.value ? 'monitored' : 'unmonitored'}`)
      return [{ id: 'probe-1', item_kind: 'mcq', content: { kind: 'single', prompt: 'Follow-up', options: ['x', 'y'] }, time_box_ms: 30_000, remaining_ms: null }]
    })
    mocks.renderProbe.mockImplementation(async () => ({ id: 'probe-1', item_kind: 'mcq', content: { kind: 'single', prompt: 'Follow-up', options: ['x', 'y'] }, time_box_ms: 30_000, remaining_ms: 30_000 }))
    mocks.answerProbe.mockImplementation(async () => { order.push('answer'); return { in_time: true } })
    mocks.finishProbes.mockImplementation(async () => { order.push('finish'); return {} })
    mocks.stop.mockImplementation(async () => { order.push('stop'); mocks.active.value = false; return 'session-1' })
    mocks.grade.mockImplementation(async () => { order.push('grade'); return result })
    const wrapper = render()
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).not.toContain('Follow-up')
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.probeStart')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Follow-up')
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.probeAnswer')!.trigger('click')
    await flushPromises()
    expect(order).toEqual(['submit', 'probes:monitored', 'answer', 'finish', 'stop', 'grade'])
    expect(wrapper.text()).toContain('learn.assessment.notPassedYet')
  })

  it('keeps frozen answers on grading failure and retries without reopening monitoring', async () => {
    mocks.grade.mockRejectedValueOnce(new Error('grading unavailable'))
    const wrapper = render()
    await flushPromises()
    await wrapper.get('input').setValue(true)
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!.trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('grading unavailable')
    expect(mocks.stop).toHaveBeenCalledOnce()
    expect(mocks.active.value).toBe(false)
    expect((wrapper.get('input').element as HTMLInputElement).checked).toBe(true)
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!.trigger('click')
    await flushPromises()
    expect(mocks.startAttempt).toHaveBeenCalledExactlyOnceWith('skill_test', 'session-1', null, false)
    expect(mocks.grade.mock.calls).toEqual([
      ['attempt-1', [{ question_id: 'question-1', selected: [0] }]],
      ['attempt-1', [{ question_id: 'question-1', selected: [0] }]],
    ])
    expect(mocks.stop).toHaveBeenCalledOnce()
    expect(wrapper.text()).toContain('learn.assessment.notPassedYet')
  })

  it('does not create an attempt after monitoring startup fails', async () => {
    mocks.start.mockRejectedValueOnce(new Error('monitoring unavailable'))
    const wrapper = render()
    await flushPromises()
    expect(wrapper.text()).toContain('monitoring unavailable')
    expect(mocks.startAttempt).not.toHaveBeenCalled()
    expect(mocks.stop).toHaveBeenCalledOnce()
  })

  it('does not create an unmonitored attempt when startup was cancelled', async () => {
    mocks.start.mockResolvedValueOnce()
    const wrapper = render()
    await flushPromises()
    expect(wrapper.text()).toContain('Assessment monitoring is not active')
    expect(wrapper.text()).not.toContain('learn.assessment.integrityOn')
    expect(mocks.startAttempt).not.toHaveBeenCalled()
  })

  it('closes monitoring if attempt creation fails and exposes retryable cleanup', async () => {
    mocks.startAttempt.mockRejectedValueOnce(new Error('attempt unavailable'))
    mocks.stop.mockRejectedValueOnce(new Error('cleanup unavailable'))
    const wrapper = render()
    await flushPromises()
    expect(wrapper.text()).toContain('attempt unavailable')
    expect(wrapper.get('[role="alert"]').text()).toContain('cleanup unavailable')
    await wrapper.get('[role="alert"] button').trigger('click')
    await flushPromises()
    expect(mocks.stop).toHaveBeenCalledTimes(2)
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(mocks.startAttempt).toHaveBeenCalledOnce()
  })

  it('cancels component startup when unmounted during monitoring startup', async () => {
    const starting = deferred<void>()
    mocks.start.mockReturnValueOnce(starting.promise)
    const wrapper = render()
    wrapper.unmount()
    starting.resolve()
    await flushPromises()
    expect(mocks.startAttempt).not.toHaveBeenCalled()
    expect(mocks.stop).toHaveBeenCalledOnce()
  })

  it('ignores a late attempt response after unmount without starting more cleanup', async () => {
    const starting = deferred<StartedAttempt>()
    mocks.startAttempt.mockReturnValueOnce(starting.promise)
    const wrapper = render()
    await flushPromises()
    wrapper.unmount()
    starting.resolve(attempt)
    await flushPromises()
    expect(mocks.stop).toHaveBeenCalledOnce()
    expect(mocks.grade).not.toHaveBeenCalled()
  })

  it('ignores late grading after unmount instead of stopping a later session', async () => {
    const grading = deferred<GradeResult>()
    mocks.grade.mockReturnValueOnce(grading.promise)
    const wrapper = render()
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!.trigger('click')
    await flushPromises()
    wrapper.unmount()
    await flushPromises()
    mocks.active.value = true
    grading.resolve(result)
    await flushPromises()
    expect(mocks.stop).toHaveBeenCalledOnce()
    expect(mocks.active.value).toBe(true)
  })

  it('does not grade twice while a submission is in flight', async () => {
    const grading = deferred<GradeResult>()
    mocks.grade.mockReturnValueOnce(grading.promise)
    const wrapper = render()
    await flushPromises()
    const submit = wrapper.findAllComponents({ name: 'AppButton' }).find(button => button.text() === 'learn.assessment.submit')!
    submit.vm.$emit('click')
    submit.vm.$emit('click')
    await flushPromises()
    expect(mocks.grade).toHaveBeenCalledOnce()
    expect((wrapper.get('input').element as HTMLInputElement).disabled).toBe(true)
    grading.resolve(result)
    await flushPromises()
    expect(mocks.stop).toHaveBeenCalledOnce()
  })

  it('tells the learner when monitoring suspends the attempt, and still lets them submit', async () => {
    const wrapper = render()
    await flushPromises()
    expect(wrapper.text()).toContain('learn.assessment.integrityOn')
    mocks.suspended.value = true
    await wrapper.get('input').setValue(true)
    expect(wrapper.get('[role="status"]').text()).toContain('learn.assessment.integritySuspended')
    expect(wrapper.text()).not.toContain('learn.assessment.integrityOn')
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!.trigger('click')
    await flushPromises()
    expect(mocks.stop).toHaveBeenCalledOnce()
    expect(mocks.grade).toHaveBeenCalledOnce()
  })

  it('freezes answers and waits for cleanup before grading', async () => {
    mocks.stop.mockRejectedValueOnce(new Error('cleanup unavailable'))
    const wrapper = render()
    await flushPromises()
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!.trigger('click')
    await flushPromises()
    expect(mocks.submitAnswers).toHaveBeenCalledOnce()
    expect(mocks.grade).not.toHaveBeenCalled()
    expect(wrapper.get('[role="alert"]').text()).toContain('cleanup unavailable')
    expect((wrapper.get('input').element as HTMLInputElement).disabled).toBe(true)
    await wrapper.get('[role="alert"] button').trigger('click')
    await flushPromises()
    const submit = wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!
    await submit.trigger('click')
    await flushPromises()
    expect(mocks.grade).toHaveBeenCalledOnce()
    expect(mocks.stop).toHaveBeenCalledTimes(2)
    expect(wrapper.text()).toContain('learn.assessment.notPassedYet')
  })
})

describe('role targeting', () => {
  const plainRole: AttemptRoleTarget = {
    role_assessment_id: 'role-plain', role_title: 'Analyst', org_name: 'Acme', camera_required: false, generated_probes: false,
    verified_device_required: false,
  }
  const cameraRole: AttemptRoleTarget = {
    role_assessment_id: 'role-cam', role_title: 'SRE', org_name: 'Acme', camera_required: true, generated_probes: false,
    verified_device_required: false,
  }

  function mockCamera(impl: () => Promise<MediaStream>) {
    const track = { label: 'OBS Virtual Camera', stop: vi.fn(), addEventListener: vi.fn() }
    const stream = {
      getTracks: () => [track],
      getVideoTracks: () => [track],
    } as unknown as MediaStream
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      value: { getUserMedia: vi.fn(impl.length ? impl : async () => stream) },
    })
    return { stream, track }
  }

  afterEach(() => {
    Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: undefined })
  })

  it('starts immediately when no role covers the skill', async () => {
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid="role-chooser"]').exists()).toBe(false)
    expect(mocks.startAttempt).toHaveBeenCalledExactlyOnceWith('skill_test', 'session-1', null, false)
  })

  it('waits for a role choice and passes the chosen role to the attempt', async () => {
    mocks.openRoles.mockResolvedValue([plainRole, cameraRole])
    mocks.startAttempt.mockResolvedValue({ ...attempt, role: plainRole })
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid="role-chooser"]').exists()).toBe(true)
    expect(mocks.start).not.toHaveBeenCalled()
    expect(mocks.startAttempt).not.toHaveBeenCalled()
    await wrapper.get('[data-testid="role-role-plain"]').setValue(true)
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    expect(mocks.start).toHaveBeenCalledExactlyOnceWith(null, false, 'assessment', { roleAssessmentId: 'role-plain', companionPhone: false })
    expect(mocks.startAttempt).toHaveBeenCalledExactlyOnceWith('skill_test', 'session-1', 'role-plain', false)
    expect(wrapper.get('[data-testid="role-banner"]').text()).toContain('learn.assessment.roleBanner')
    expect(mocks.setCameraOptedIn).not.toHaveBeenCalled()
  })

  /** A desktop session the backend put on `core` against `floor`. */
  function coreSelection(floor: SelectedProfile['policy_floor']): SelectedProfile {
    const budget = { detect_ms: 250, liveness_ms: 60, track_ms: 15, detect_interval: 3000 }
    return {
      profile: 'core',
      inputs: {
        device_attested: false,
        capabilities: { camera: false, microphone: false, companion_phone: false },
        consent: { camera: false, microphone: false, companion_phone: false },
        budget: null,
        floor: floor.required,
      },
      excluded: [
        { profile: 'attested', reasons: ['not_attested'] },
        { profile: 'camera', reasons: ['no_camera'] },
        { profile: 'full', reasons: ['not_attested', 'no_camera'] },
      ],
      not_run: ['device_attestation', 'camera'],
      benchmark: null,
      camera_budget: budget,
      full_budget: budget,
      policy_floor: floor,
    }
  }

  it('tells the learner the chosen trust profile alongside the first item', async () => {
    mocks.openRoles.mockResolvedValue([plainRole])
    mocks.start.mockImplementation(async () => {
      mocks.active.value = true
      mocks.trustProfile.value = coreSelection({ required: 'core', profile: 'core', satisfied: true, missing: [] })
    })
    const wrapper = render()
    await flushPromises()
    await wrapper.get('[data-testid="role-role-plain"]').setValue(true)
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    const notice = wrapper.get('[data-testid="trust-profile-notice"]')
    expect(notice.text()).toContain('sentinel.trust.notice.title')
    expect(notice.text()).toContain('sentinel.trust.notice.floorMet')
    expect(notice.text()).toContain('sentinel.trust.raise.connect_camera')
    expect(wrapper.text()).toContain('Question')
  })

  it('stops before any item is served when the profile misses the sponsor minimum', async () => {
    mocks.openRoles.mockResolvedValue([plainRole])
    mocks.start.mockImplementation(async () => {
      mocks.active.value = true
      mocks.trustProfile.value = coreSelection({ required: 'attested', profile: 'core', satisfied: false, missing: ['device_attestation'] })
    })
    const wrapper = render()
    await flushPromises()
    await wrapper.get('[data-testid="role-role-plain"]').setValue(true)
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    expect(mocks.startAttempt).not.toHaveBeenCalled()
    expect(mocks.stop).toHaveBeenCalledOnce()
    const notice = wrapper.get('[data-testid="trust-profile-notice"]')
    expect(notice.text()).toContain('sentinel.trust.notice.floorUnmet')
    expect(notice.text()).toContain('sentinel.trust.raise.attested_device')
    expect(notice.text()).not.toContain('sentinel.trust.raise.connect_camera')
    expect(wrapper.text()).not.toContain('Question')
    await wrapper.get('[data-testid="trust-profile-retry"]').trigger('click')
    expect(mocks.go).toHaveBeenCalledWith(0)
  })

  it('asks before generated follow-ups may use the learner answers', async () => {
    const generatedRole: AttemptRoleTarget = { ...plainRole, role_assessment_id: 'role-gen', generated_probes: true }
    mocks.openRoles.mockResolvedValue([plainRole, generatedRole])
    mocks.startAttempt.mockResolvedValue({ ...attempt, role: generatedRole })
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid="generated-probe-consent"]').exists()).toBe(false)
    await wrapper.get('[data-testid="role-role-gen"]').setValue(true)
    const consent = wrapper.get('[data-testid="generated-probe-consent"] input')
    expect((consent.element as HTMLInputElement).checked).toBe(false)
    await consent.setValue(true)
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    expect(mocks.startAttempt).toHaveBeenCalledExactlyOnceWith('skill_test', 'session-1', 'role-gen', true)
  })

  const deviceRole: AttemptRoleTarget = { ...plainRole, role_assessment_id: 'role-device', verified_device_required: true }
  const desktop = { platform_attestation: false, companion_phone: true, android_attestation: false, verified_device: false }

  it('names a role that requires a verified device and blocks it on a desktop before monitoring', async () => {
    mocks.openRoles.mockResolvedValue([plainRole, deviceRole])
    mocks.invoke.mockImplementation(async (command: string) => command === 'integrity_device_support' ? desktop : null)
    const wrapper = render()
    await flushPromises()
    expect(wrapper.get('[data-testid="role-chooser"]').text()).toContain('learn.assessment.verifiedDeviceBadge.iphone')
    await wrapper.get('[data-testid="role-role-device"]').setValue(true)
    expect(wrapper.get('[data-testid="verified-device-gate"]').text()).toContain('learn.assessment.verifiedDeviceNote.iphone')
    expect((wrapper.get('[data-testid="start-attempt"]').element as HTMLButtonElement).disabled).toBe(true)
    // Another role starts as before.
    await wrapper.get('[data-testid="role-role-plain"]').setValue(true)
    expect(wrapper.find('[data-testid="verified-device-gate"]').exists()).toBe(false)
    expect((wrapper.get('[data-testid="start-attempt"]').element as HTMLButtonElement).disabled).toBe(false)
    expect(mocks.start).not.toHaveBeenCalled()
  })

  it('turns the backend refusal into taking the attempt on a phone', async () => {
    mocks.openRoles.mockResolvedValue([deviceRole])
    mocks.startAttempt.mockRejectedValue(
      'verified_device_required:phone: this requires a verified device; take the attempt in Alexandria on an iPhone or Android phone',
    )
    const wrapper = render()
    await flushPromises()
    await wrapper.get('[data-testid="role-role-device"]').setValue(true)
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid="verified-device-gate"]').text()).toContain('learn.assessment.verifiedDeviceNote.phone')
    expect(wrapper.text()).not.toContain('verified_device_required:')
    expect(mocks.stop).toHaveBeenCalled()
  })

  it('lets the learner decline a role and starts without one', async () => {
    mocks.openRoles.mockResolvedValue([plainRole])
    const wrapper = render()
    await flushPromises()
    await wrapper.get('[data-testid="role-none"]').setValue(true)
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    expect(mocks.startAttempt).toHaveBeenCalledExactlyOnceWith('skill_test', 'session-1', null, false)
  })

  it('blocks a camera-required role until the camera is on, then opts the session in', async () => {
    mocks.openRoles.mockResolvedValue([cameraRole])
    mocks.startAttempt.mockResolvedValue({ ...attempt, role: cameraRole })
    const { track } = mockCamera(() => Promise.reject(new Error('unused')))
    const wrapper = render()
    await flushPromises()
    await wrapper.get('[data-testid="role-role-cam"]').setValue(true)
    await flushPromises()
    const startButton = () => wrapper.get('[data-testid="start-attempt"]').element as HTMLButtonElement
    expect(wrapper.find('[data-testid="camera-gate"]').exists()).toBe(true)
    expect(startButton().disabled).toBe(true)
    await wrapper.get('[data-testid="camera-enable"]').trigger('click')
    await flushPromises()
    await new Promise(resolve => setTimeout(resolve, 0))
    await flushPromises()
    expect(mocks.reportCameraDevice).toHaveBeenCalledWith('OBS Virtual Camera')
    expect(wrapper.text()).toContain('learn.assessment.cameraReady')
    expect(startButton().disabled).toBe(false)
    expect(mocks.setCameraOptedIn).not.toHaveBeenCalled()
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    expect(mocks.start).toHaveBeenCalledExactlyOnceWith(null, true, 'assessment', { roleAssessmentId: 'role-cam', companionPhone: false })
    expect(mocks.startAttempt).toHaveBeenCalledExactlyOnceWith('skill_test', 'session-1', 'role-cam', false)
    expect(mocks.setCameraOptedIn).toHaveBeenCalledWith(true)
    expect(wrapper.find('[data-testid="camera-lost"]').exists()).toBe(false)
    wrapper.unmount()
    await flushPromises()
    expect(track.stop).toHaveBeenCalled()
  })

  it('keeps the start blocked and shows the error when the camera is refused', async () => {
    mocks.openRoles.mockResolvedValue([cameraRole])
    Object.defineProperty(navigator, 'mediaDevices', {
      configurable: true,
      value: { getUserMedia: vi.fn(async () => { throw new Error('Permission denied') }) },
    })
    const wrapper = render()
    await flushPromises()
    await wrapper.get('[data-testid="role-role-cam"]').setValue(true)
    await wrapper.get('[data-testid="camera-enable"]').trigger('click')
    await flushPromises()
    expect(wrapper.text()).toContain('Permission denied')
    expect((wrapper.get('[data-testid="start-attempt"]').element as HTMLButtonElement).disabled).toBe(true)
    expect(mocks.start).not.toHaveBeenCalled()
  })

  it('tells a resumed camera-required attempt to turn the camera back on', async () => {
    mocks.openRoles.mockResolvedValue([plainRole])
    mocks.startAttempt.mockResolvedValue({ ...attempt, role: cameraRole })
    const wrapper = render()
    await flushPromises()
    await wrapper.get('[data-testid="role-none"]').setValue(true)
    await wrapper.get('[data-testid="start-attempt"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="camera-lost"]').exists()).toBe(true)
  })
})

describe('answering a credential request', () => {
  const CLOUD = 'https://cloud.example'
  function target(overrides: Partial<RequestAttemptTarget> = {}): RequestAttemptTarget {
    return {
      request_id: 'req-1', organization: 'Acme', role_label: 'Engineer',
      issuance_policy: { min_trust_profile: 'core' }, camera_required: false, attestation_required: false,
      ...overrides,
    }
  }
  function armRequest(prepared: RequestAttemptTarget) {
    mocks.query = { request: 'req-1', directory: CLOUD }
    mocks.invoke.mockImplementation(async (command: string) => {
      switch (command) {
        case 'exchange_prepare_assessment': return prepared
        case 'exchange_start_assessment': return attempt
        case 'guardian_preview_assessment_disclosure': return []
        default: return null
      }
    })
  }

  it('verifies the request first and names it when the trust profile is chosen', async () => {
    armRequest(target())
    const wrapper = render()
    await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('exchange_prepare_assessment', { directoryUrl: CLOUD, requestId: 'req-1' })
    expect(mocks.openRoles).not.toHaveBeenCalled()
    expect(mocks.start).toHaveBeenCalledExactlyOnceWith(null, false, 'assessment', {
      roleAssessmentId: null, companionPhone: false, exchangeRequestId: 'req-1',
    })
    expect(mocks.invoke).toHaveBeenCalledWith('exchange_start_assessment', {
      directoryUrl: CLOUD, requestId: 'req-1', integritySessionId: 'session-1',
    })
    expect(wrapper.find('[data-testid="role-banner"]').text()).toContain('learn.assessment.roleBanner')
  })

  it('stops at the camera gate when the request floor needs the camera', async () => {
    armRequest(target({ issuance_policy: { min_trust_profile: 'camera' }, camera_required: true }))
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid="request-intro"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="camera-gate"]').text()).toContain('learn.assessment.requestCameraNote')
    expect(wrapper.find('[data-testid="role-none"]').exists()).toBe(false)
    expect((wrapper.get('[data-testid="start-attempt"]').element as HTMLButtonElement).disabled).toBe(true)
    expect(mocks.start).not.toHaveBeenCalled()
  })

  it('says before starting that a request requiring a verified device is taken on a phone', async () => {
    armRequest(target({ issuance_policy: { required_assurance_level: 'device_attested' } }))
    const wrapper = render()
    await flushPromises()
    expect(wrapper.get('[data-testid="verified-device-gate"]').text()).toContain('learn.assessment.verifiedDeviceNote.iphone')
    expect(mocks.start).not.toHaveBeenCalled()
  })

  it('shows why when the request cannot be verified, and starts nothing', async () => {
    mocks.query = { request: 'req-1', directory: CLOUD }
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'exchange_prepare_assessment') throw new Error('this organisation could not be verified')
      return null
    })
    const wrapper = render()
    await flushPromises()
    expect(wrapper.text()).toContain('this organisation could not be verified')
    expect(mocks.start).not.toHaveBeenCalled()
  })
})

describe('question rendering', () => {
  it('shows the named audience before displaying or timing the first question', async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'guardian_preview_assessment_disclosure') return [{
        link_id: 'link-fern', recipient_name: 'Fern', link_status: 'active',
        disclosure_scope: 'outcome_only', will_share: true, locked: false, example_summary: 'Score only',
      }]
      return null
    })
    const wrapper = render()
    await flushPromises()
    expect(wrapper.text()).toContain('Fern')
    expect(wrapper.text()).not.toContain('Question')
    expect(mocks.present).not.toHaveBeenCalled()
    await wrapper.get('[data-testid="confirm-audience"]').trigger('click')
    await flushPromises()
    expect(mocks.invoke).toHaveBeenCalledWith('guardian_lock_assessment_disclosure', {
      attemptId: 'attempt-1', isPractice: false,
      entries: [{ link_id: 'link-fern', disclosure_scope: 'outcome_only' }],
    })
    expect(wrapper.text()).toContain('Question')
  })

  it('keeps one selection for a single-answer question', async () => {
    mocks.startAttempt.mockResolvedValue({
      ...attempt,
      questions: [{ id: 'question-1', prompt: 'Question', options: ['One', 'Two'], multiple: false, difficulty: 2 }],
    })
    const wrapper = render()
    await flushPromises()
    const inputs = wrapper.findAll('input')
    expect(inputs.map(i => i.attributes('type'))).toEqual(['radio', 'radio'])
    expect(wrapper.text()).toContain('learn.assessment.chooseOne')
    await inputs[0]!.trigger('change')
    await inputs[1]!.trigger('change')
    await wrapper.findAll('button').find(button => button.text() === 'learn.assessment.submit')!.trigger('click')
    await flushPromises()
    expect(mocks.grade.mock.calls[0]?.[1]).toEqual([{ question_id: 'question-1', selected: [1] }])
  })

  it('reports each served item and every selection as response events', async () => {
    mocks.startAttempt.mockResolvedValue({
      ...attempt,
      questions: [
        { id: 'single', prompt: 'Pick one', options: ['Alpha', 'Beta'], multiple: false, difficulty: 4 },
        { id: 'multi', prompt: 'Pick all', options: ['A', 'B'], multiple: true, difficulty: 1 },
      ],
    })
    const wrapper = render()
    await flushPromises()
    expect(mocks.present.mock.calls).toEqual([
      ['single', { chars: 17, difficulty: 4, input: 'choice' }],
      ['multi', { chars: 10, difficulty: 1, input: 'choice' }],
    ])
    const inputs = wrapper.findAll('input')
    await inputs[0]!.trigger('change')
    await inputs[1]!.trigger('change')
    await inputs[2]!.trigger('change')
    await inputs[3]!.trigger('change')
    await inputs[2]!.trigger('change')
    expect(mocks.input.mock.calls).toEqual([
      ['single', { changesAnswer: false }],
      ['single', { changesAnswer: true }],
      ['multi', { changesAnswer: false }],
      ['multi', { changesAnswer: false }],
      ['multi', { changesAnswer: true }],
    ])
  })

  it('names the skill from the taxonomy on the result screen', async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'assessment_recover') return { score: 1, passed: true, credential_id: 'credential-1' }
      if (command === 'get_skill') return { skill: { name: 'Big-O Analysis' } }
      return null
    })
    const wrapper = render()
    await flushPromises()
    expect(wrapper.get('[data-testid="result-skill"]').text()).toBe('Big-O Analysis')
  })

  it('tells the learner when the credential could only carry session-bound evidence', async () => {
    const graded: GradeResult = {
      score: 1,
      passed: true,
      credential_id: 'credential-1',
      attestation_evidence: { binding: 'session', reason: 'the paired phone is no longer linked to this session' },
    }
    mocks.invoke.mockImplementation(async (command: string) => (command === 'assessment_recover' ? graded : null))
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid="session-bound-evidence"]').exists()).toBe(true)
  })

  it('says nothing about evidence when the credential is bound to it', async () => {
    const graded: GradeResult = {
      score: 1,
      passed: true,
      credential_id: 'credential-1',
      attestation_evidence: { binding: 'credential' },
    }
    mocks.invoke.mockImplementation(async (command: string) => (command === 'assessment_recover' ? graded : null))
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid="session-bound-evidence"]').exists()).toBe(false)
  })
})

it('withholds questions and response timing when locking fails', async () => {
  const row = { link_id: 'fern', recipient_name: 'Fern', link_status: 'active', disclosure_scope: 'outcome_only', will_share: true, locked: false }
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'guardian_preview_assessment_disclosure') return [row]
    if (cmd === 'guardian_lock_assessment_disclosure') throw new Error('Access changed')
    return null
  })
  const wrapper = render()
  await flushPromises()
  await wrapper.get('[data-testid="confirm-audience"]').trigger('click')
  await flushPromises()
  expect(wrapper.text()).toContain('Access changed')
  expect(wrapper.text()).not.toContain('Question')
  expect(mocks.present).not.toHaveBeenCalled()
  expect(mocks.saveDraft).not.toHaveBeenCalled()
})

it('resumes the original frozen audience without locking it a second time', async () => {
  mocks.startAttempt.mockResolvedValue({ ...attempt, private_retry: true, audience_locked: true })
  mocks.invoke.mockImplementation(async (cmd: string) => cmd === 'guardian_preview_assessment_disclosure'
    ? [{ link_id: 'fern', recipient_name: 'Fern', link_status: 'active', disclosure_scope: 'none', will_share: false, locked: true }]
    : null)
  const wrapper = render()
  await flushPromises()
  expect(wrapper.text()).toContain('learn.notebook.privateAttempt')
  expect(wrapper.find('input').exists()).toBe(false)
  await wrapper.get('[data-testid="confirm-audience"]').trigger('click')
  await flushPromises()
  expect(wrapper.text()).toContain('Question')
  expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'guardian_lock_assessment_disclosure')).toBe(false)
})

it('locks additional graded evidence for only the adult the learner selects before answering', async () => {
  mocks.invoke.mockImplementation(async (cmd: string) => cmd === 'guardian_preview_assessment_disclosure'
    ? ['Fern','Jo'].map(name => ({ link_id: name, recipient_name: name, link_status: 'active', disclosure_scope: 'outcome_only', will_share: true, locked: false })) : null)
  const runner = render()
  await flushPromises()
  expect(mocks.present).not.toHaveBeenCalled()
  await runner.get('[data-evidence="Fern"]').setValue(true)
  await runner.get('[data-testid="confirm-audience"]').trigger('click')
  await flushPromises()
  expect(mocks.invoke).toHaveBeenCalledWith('guardian_lock_assessment_disclosure', {
    attemptId: 'attempt-1', isPractice: false,
    entries: [{ link_id: 'Fern', disclosure_scope: 'outcome_and_evidence', share_breakdown: true },
      { link_id: 'Jo', disclosure_scope: 'outcome_only' }],
  })
  expect(runner.text()).toContain('Question')
})
