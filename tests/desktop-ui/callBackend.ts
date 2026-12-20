import type {
  HiringRecord, InterviewBundle, InterviewConsentChoices, InterviewCriterion, InterviewParticipant, InterviewParticipantRole, InterviewTranscriptSegment,
  TutoringPeer, TutoringSessionInfo, TutoringSessionStatus, InterviewAgenda, InterviewSchedule, CalendarAccess,
} from '@/types'
import type { PanelInterview } from '@/composables/usePanel'
import type { SettingEntry } from '@/composables/useSettings'

/**
 * Whose call the fixture opens: the person's own interview, a seat on an
 * organisation's panel, the candidate's side of an interview, or open tutoring.
 */
export type CallSeat = 'own' | 'panel' | 'candidate' | 'tutoring'

/** One person in the fake call. The first is this device. */
export interface CallParticipant {
  id: string
  /** The room's id for them (`self` for this device). */
  nodeId: string
  name: string
  role: InterviewParticipantRole
  /** Their placeholder video is on. */
  video: boolean
  announced: boolean
  /** Their microphone is on. */
  micOn: boolean
  /** They are speaking now. */
  speaking: boolean
}

export interface CallScenario {
  lobby?: boolean
  seat: CallSeat
  /** People in the call, this device included. */
  people: number
  /** Transcript segments already said. */
  transcript: number
  collapsed?: boolean
  voiceChecks?: boolean
  /** The candidate is running the integrity check. */
  checks?: boolean
  /** Everyone but this device has yet to send their choices. */
  choicesPending?: boolean
  theme?: 'light' | 'dark'
  /**
   * The candidate's calendar: `file` (the default, as on every platform
   * today) offers a calendar file; `native` stands in for a device calendar
   * that has not been asked yet and, once allowed, has one busy time.
   */
  calendar?: 'file' | 'native'
}

const NAMES = ['Priya Raman', 'Jordan Ellis', 'Amara Okafor', 'Kenji Watanabe', 'Lucía Romero', 'Tomas Novak']

/**
 * The people in a scenario's call, this device first: the interviewer, then
 * the candidate, then observers. On the candidate's seat the two swap.
 */
export function callParticipants(scenario: CallScenario): CallParticipant[] {
  const roles: InterviewParticipantRole[] = scenario.seat === 'candidate' ? ['candidate', 'interviewer'] : ['interviewer', 'candidate']
  return Array.from({ length: Math.max(scenario.people, 1) }, (_, index) => ({
    id: `participant-${index + 1}`,
    nodeId: index === 0 ? 'self' : `node-${index + 1}`,
    name: NAMES[index % NAMES.length]!,
    role: roles[index] ?? 'observer',
    video: true,
    announced: index !== 1,
    micOn: index !== 2,
    speaking: index === 3,
  }))
}

/**
 * A live interview call over a fake host, for the interviewer's page
 * (`/interviews/:id`) and a panel seat (`/panel/:id`): a live interview
 * bundle, a panel seat whose room is open, and a tutoring room this device
 * is already in, with the participants as its peers.
 *
 * The fake room channel is the host's event stream: `room.emit` delivers a
 * `tutoring:*` event to the page's listeners, and `room.showVideo` sends each
 * participant's placeholder frame. No command here opens a camera, a
 * microphone, a room or a network connection; the commands that would are
 * recorded in `forbidden` and refused. Unknown commands are recorded in
 * `unexpected`, then answered with an empty list (`list_*`, `*_list`) or null.
 */
export function callBackend(scenario: CallScenario) {
  const people = callParticipants(scenario)
  const sessionId = scenario.seat === 'panel' ? 'seat-fixture' : 'interview-fixture'
  const roomId = 'room-fixture'
  const created = '2026-12-05T09:00:00Z'
  const startedAt = Date.parse('2026-12-05T09:30:00Z')

  // Each person's choices as their own device sent them; this device's own
  // seat chose here. With `choicesPending`, nobody else has answered yet.
  const participants: InterviewParticipant[] = people.map((person, index) => {
    const pending = !!scenario.choicesPending && person.nodeId !== 'self'
    const voice = person.role === 'candidate' && !!scenario.voiceChecks
    return {
      id: person.id, session_id: sessionId, peer_id: person.nodeId === 'self' || pending ? null : person.nodeId,
      display_name: person.name, role: person.role, pseudonym: `P${person.id.slice(-1)}`,
      consent_transcription: !pending, consent_audio_recording: false, consent_video_recording: false,
      consent_sentinel: voice, consent_camera: false, consent_voice: voice,
      consented_at: pending ? null : created, revoked_at: null,
      consent_source: pending ? null : 'own_device',
      member_id: scenario.seat === 'panel' && person.role !== 'candidate' ? `panelist-${index + 1}` : null,
      this_device: person.nodeId === 'self',
    }
  })
  /** The latest choices each node's device announced, as the host verified them. */
  const announced = new Map<string, { subject: unknown, choices: InterviewConsentChoices }>()
  const criteria: InterviewCriterion[] = ['System design', 'Communication', 'Testing habits'].map((label, position) => ({
    id: `criterion-${position + 1}`, session_id: sessionId, label, position, status: 'not_covered', notes: null, follow_ups: [],
  }))
  const speakers = participants.slice(0, 2)
  const transcript: InterviewTranscriptSegment[] = Array.from({ length: scenario.transcript }, (_, index) => {
    const speaker = speakers[index % speakers.length]!
    return {
      id: `segment-${index + 1}`, session_id: sessionId, participant_id: speaker.id, speaker_label: speaker.display_name,
      text: `Segment ${index + 1}: I would split the service so each part owns its data, then measure where the latency goes before changing anything else.`,
      start_ms: index * 15_000, end_ms: index * 15_000 + 12_000, is_final: true, confidence: 0.92, source: 'manual', created_at: created,
    }
  })
  const bundle: InterviewBundle = {
    session: {
      id: sessionId, title: scenario.seat === 'panel' ? 'Backend engineer panel' : 'Backend engineer interview',
      objective: 'Structured interview', role_assessment_id: null, tutoring_session_id: scenario.lobby ? null : roomId, status: scenario.lobby ? 'ready' : 'live',
      duration_minutes: 45, retention_days: 30, record_audio: false, record_video: false, sentinel_enabled: false,
      integrity_session_id: null, summary: null, conclusion: null, created_at: created,
      started_at: scenario.lobby ? null : new Date(startedAt).toISOString(), ended_at: null, expires_at: '2027-01-04T09:00:00Z',
    },
    participants, criteria, transcript, notes: [], followups: [],
  }

  const panel: PanelInterview | null = scenario.seat === 'panel'
    ? {
        interviewId: 'cloud-interview-fixture', organization: 'Fixture Labs', orgDomain: 'fixture.example', roleLabel: 'Backend engineer',
        status: 'accepted', chosenSlot: startedAt / 1000, candidate: { did: 'did:key:candidate-fixture', displayName: people[1]?.name ?? null },
        criteria: criteria.map(item => item.label), me: { id: 'panelist-1', name: people[0]!.name },
        panel: people.filter(person => person.role !== 'candidate').map((person, index) => ({ id: `panelist-${index + 1}`, name: person.name })),
        room: {
          ticket: scenario.lobby ? null : 'ticket-fixture', openingId: scenario.lobby ? null : 'opening-fixture', eventId: null,
          openedAt: scenario.lobby ? null : created, expiresAt: null, live: !scenario.lobby,
        },
        candidateEvidence: [], integrity: null,
      }
    : null

  const peers = (): TutoringPeer[] => people.slice(1).map(person => ({
    node_id: person.nodeId, display_name: person.name, broadcasts: person.video ? ['video', 'audio'] : ['audio'], connected: true,
    mic_on: person.announced ? person.micOn : null, speaking: person.announced ? person.speaking : null,
  }))
  let inRoom = !scenario.lobby
  const self = people[0]!
  // The camera is published but has no system name, so the page keeps the
  // room's self frame and never opens a camera preview of its own.
  const status = (): TutoringSessionStatus => ({
    session_id: roomId, session_title: room.title, ticket: 'ticket-fixture', requires_guardian: false, peers: peers(),
    video_enabled: self.video, audio_enabled: self.micOn, self_speaking: self.speaking, screen_sharing: false, camera_name: null, started_at: startedAt,
  })
  const kinds = { own: 'interview_assistant', panel: 'interview_panel', candidate: 'interview_candidate', tutoring: 'tutoring' } as const
  const cloudInterviewId = 'cloud-interview-fixture'
  const cloud = 'https://cloud.fixture.example'
  const room: TutoringSessionInfo = { id: roomId, title: scenario.seat === 'tutoring' ? 'Algebra study group' : bundle.session.title,
    ticket: 'ticket-fixture', status: 'active', created_at: created, ended_at: null, kind: kinds[scenario.seat],
    context_id: scenario.seat === 'candidate' ? cloudInterviewId : scenario.seat === 'tutoring' ? null : sessionId }
  // The candidate's accepted invitation, which names the role and organisation.
  const history: HiringRecord[] = scenario.seat === 'candidate'
    ? [{ id: cloudInterviewId, kind: 'interview', directory_url: cloud, organization: 'Fixture Labs', role_label: 'Backend engineer',
        decision: 'accept', chosen_slot: startedAt / 1000, meeting_url: null, responded_at: created, payload_json: '{}' }]
    : []

  // The candidate's application and its booked round: the agenda and the
  // times on offer come from the organisation's Cloud through the host.
  const roundLink = { application_id: 'application-fixture', round_id: 'round-fixture' }
  const at = (iso: string, minutes: number) => ({ starts_at: iso, ends_at: new Date(Date.parse(iso) + minutes * 60_000).toISOString() })
  /** `days` from today at `hour` UTC. */
  const ahead = (days: number, hour: number) => {
    const day = new Date()
    day.setUTCHours(0, 0, 0, 0)
    return new Date(day.getTime() + days * 86_400_000 + hour * 3_600_000).toISOString()
  }
  const slot = (slot_id: string, iso: string, state: 'offered' | 'booked') =>
    ({ round_id: roundLink.round_id, slot_id, ...at(iso, 60), zone: 'UTC', state })
  const schedule: InterviewSchedule = {
    application_id: roundLink.application_id, cloud_origin: cloud, organisation: 'Fixture Labs',
    rounds: [{
      round_id: roundLink.round_id, revision: 3, title: 'Technical interview', zone: 'UTC', duration_minutes: 60, status: 'booked',
      booked_slot_id: 'slot-booked', interview_id: cloudInterviewId,
      slots: [
        slot('slot-booked', new Date(startedAt).toISOString(), 'booked'),
        // Offered times lie ahead of today, since the sheet drops past ones.
        slot('slot-2', ahead(3, 10.5), 'offered'),
        slot('slot-3', ahead(3, 14), 'offered'),
        slot('slot-4', ahead(4, 11), 'offered'),
      ],
    }],
  }
  const agenda: InterviewAgenda = {
    round_id: roundLink.round_id, total_minutes: 60, candidate_minutes: 10,
    items: [
      { title: 'Introductions', minutes: 5, kind: 'other', skill_id: null, probe_bloom: null },
      { title: 'Rust systems programming', minutes: 20, kind: 'criterion', skill_id: 'skill-rust', probe_bloom: 3 },
      { title: 'Vue 3 front end', minutes: 15, kind: 'criterion', skill_id: 'skill-vue', probe_bloom: 2 },
      { title: 'Automated testing', minutes: 10, kind: 'criterion', skill_id: 'skill-testing', probe_bloom: 2 },
      { title: '', minutes: 10, kind: 'candidate_questions', skill_id: null, probe_bloom: null },
    ],
  }
  const calendar: CalendarAccess = scenario.calendar === 'native'
    ? { platform_support: 'native', permission: 'not_asked' }
    : { platform_support: 'file_only', permission: 'not_asked' }

  const entry = (key: string, kind: SettingEntry['kind'], value: string): SettingEntry => ({
    key, scope: 'sync', category: '', label: key, description: '', kind, default_value: value, current_value: value, is_default: true,
  })
  const settings: SettingEntry[] = [
    entry('ui.theme', 'string', scenario.theme ?? 'light'),
    entry('ui.sidebar_collapsed', 'bool', String(!!scenario.collapsed)),
    entry('ui.sidebar_sections', 'json', '{}'),
  ]

  // ── The fake room channel: host events by name ──────────────────────
  const callbacks = new Map<number, (message: unknown) => void>()
  const listeners = new Map<string, number[]>()
  let nextCallback = 1
  function emit(event: string, payload: unknown) {
    for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload })
  }
  function setAudio(nodeId: string, micOn: boolean, speaking: boolean) {
    const person = people.find(person => person.nodeId === nodeId)
    if (!person) throw new Error(`Unknown call participant ${nodeId}`)
    Object.assign(person, { announced: true, micOn, speaking })
    emit('tutoring:participant-audio', { session_id: roomId, node_id: nodeId, mic_on: micOn, speaking })
  }
  /**
   * A participant's own device announces their choices on the room channel.
   * The host records them when the page asks, against the participant the
   * message names, as the backend does.
   */
  function consent(nodeId: string, choices: InterviewConsentChoices) {
    const person = people.find(item => item.nodeId === nodeId)
    if (!person) throw new Error(`Unknown call participant ${nodeId}`)
    const subject = person.role === 'candidate' ? 'candidate' : { panelist: { member_id: participants.find(item => item.id === person.id)?.member_id ?? '' } }
    announced.set(nodeId, { subject, choices })
    emit('tutoring:interview-consent', { sender: nodeId, sender_name: person.name, subject, choices, timestamp: Date.now() })
  }
  function receiveConsent(sender: string) {
    const message = announced.get(sender)
    if (!message) throw new Error('no choices from that device in this call')
    const person = people.find(item => item.nodeId === sender)!
    const row = participants.find(item => item.id === person.id)!
    Object.assign(row, {
      peer_id: sender, consent_transcription: message.choices.transcript, consent_sentinel: message.choices.integrity,
      consent_camera: message.choices.camera, consent_voice: message.choices.voice, consented_at: new Date().toISOString(),
      consent_source: 'own_device',
    })
    return structuredClone(row)
  }
  /** Send every participant whose video is on their placeholder frame. */
  function showVideo() {
    for (const person of people) {
      if (person.video) emit('tutoring:video-frame', { node_id: person.nodeId, jpeg_b64: placeholderFrame(person), width: 320, height: 180 })
    }
  }

  const calls: string[] = []
  /** What this device announced as its own choices. */
  const sentConsent: { subject: unknown, choices: InterviewConsentChoices }[] = []
  const unexpected: string[] = []
  const forbidden: string[] = []
  /** Commands that would open a device, a room or the network. */
  const FORBIDDEN = new Set([
    'tutoring_create_room', 'tutoring_join_room', 'tutoring_set_camera', 'tutoring_toggle_screen_share',
    'tutoring_check_devices', 'interview_panel_open', 'interview_panel_set_room', 'p2p_start',
    // Only the candidate's own integrity check starts a session, and only on their seat.
    ...(scenario.checks && scenario.seat === 'candidate' ? [] : ['integrity_start_session']),
  ])
  const answers: Record<string, unknown> = {
    get_incompatible_profile_data: null, get_profile_cleanup_required: false,
    list_profiles: [{ id: 'profile-call', network_id: 'fixture-network', display_name: people[0]!.name, avatar: { kind: 'identicon' },
      color: '#2f5d50', created_at: created, last_unlocked_at: created }],
    get_active_profile_id: 'profile-call', get_profile_session_token: 'session-call',
    get_account_status: { roles: ['learner', 'instructor'], activation_state: 'active', is_minor: false },
    p2p_status: { is_running: false, peer_id: null, listening_addresses: [], connected_peers: 0, subscribed_topics: [], nat_status: 'unknown', relay_addresses: [] },
    tutoring_list_devices: {
      audio_inputs: [{ id: 'mic-1', name: 'Fixture microphone', is_default: true }],
      audio_outputs: [{ id: 'out-1', name: 'Fixture speaker', is_default: true }],
      cameras: [{ index: 'front', name: 'Fixture camera' }], selected_audio_input: null, selected_audio_output: null },
    hiring_interview_room: { directoryUrl: 'https://fixture.example', ticket: null, openedAt: null, integrityCheck: true },
    // What the candidate's check sent, once it has run.
    hiring_interview_integrity_sent: scenario.checks && scenario.seat === 'candidate'
      ? [{ integrity_session_id: 'integrity-fixture', interview_id: cloudInterviewId, organization: 'Fixture Labs', sent_at: created,
          report: { outcome: 'clear', score: 96, started_at: startedAt / 1000, ended_at: startedAt / 1000 + 1800, snapshots: 60, camera: false,
            camera_coverage: 0, flags: [], assurance_level: 'local', verification_rung: 'none' } }]
      : [],
    tutoring_test_speaker: null, tutoring_open_media_settings: null,
    interview_set_criterion: null, tutoring_send_chat: null, tutoring_send_transcript: null, tutoring_send_interview_signal: null,
    tutoring_diagnostics: null, interview_recommend_followups: [], interview_followups_for_signal: [],
    hydrate_catalog_courses: 0, notifications_unread_count: 0,
    // The candidate's lobby (`/interview-room/fixture`) and their call both read the accepted invitation.
    hiring_history: [...history, { id: 'fixture', directory_url: 'https://fixture.example', kind: 'interview', decision: 'accept',
      organization: 'Fixture Labs', role_label: 'Backend engineer', chosen_slot: startedAt / 1000 }],
    integrity_start_session: { session_id: 'integrity-fixture' },
    ...(scenario.seat === 'candidate' ? {
      interview_round_for: roundLink,
      interview_agenda: agenda,
      interview_schedule: schedule,
      interview_slot_ics: 'BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n',
    } : {}),
  }

  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    calls.push(command)
    if (FORBIDDEN.has(command)) {
      forbidden.push(command)
      throw new Error(`The call fixture never runs ${command}`)
    }
    switch (command) {
      case 'plugin:event|listen': {
        const { event, handler } = args as { event: string, handler: number }
        listeners.set(event, [...(listeners.get(event) ?? []), handler])
        return handler
      }
      case 'plugin:event|unlisten': {
        const { event, eventId } = args as { event: string, eventId: number }
        listeners.set(event, (listeners.get(event) ?? []).filter(id => id !== eventId))
        return null
      }
      case 'list_settings': return structuredClone(settings)
      case 'set_setting': {
        const found = settings.find(item => item.key === args?.key)
        if (found) found.current_value = String(args?.value)
        return null
      }
      case 'interview_get': return args?.id === sessionId ? structuredClone(bundle) : null
      case 'interview_receive_consent':
        if (args?.sessionId !== sessionId) throw new Error('these choices belong to a different interview')
        return receiveConsent(String(args.sender))
      case 'tutoring_send_interview_consent':
        sentConsent.push(structuredClone(args) as { subject: unknown, choices: InterviewConsentChoices })
        return null
      case 'interview_panel_status':
        if (!panel) throw new Error('not a panel interview')
        return structuredClone(panel)
      case 'tutoring_status': return inRoom ? status() : null
      case 'tutoring_list_sessions': return scenario.lobby ? [] : [structuredClone(room)]
      case 'tutoring_leave_room':
        inRoom = false
        return null
      case 'interview_set_status':
        if (args?.id !== sessionId || args.status !== 'completed') throw new Error('Unexpected interview transition')
        bundle.session.status = 'completed'
        return structuredClone(bundle)
      case 'interview_generate_summary': return 'Fixture review'
      case 'tutoring_peers': return peers()
      case 'tutoring_toggle_audio': self.micOn = Boolean(args?.enable); return self.micOn
      case 'tutoring_toggle_video': self.video = Boolean(args?.enable); return self.video
      case 'device_calendar_access': return structuredClone(calendar)
      case 'device_calendar_request':
        if (calendar.platform_support === 'native') calendar.permission = 'granted'
        return structuredClone(calendar)
      case 'device_calendar_busy':
        if (calendar.permission !== 'granted') throw new Error('file_only: this device offers no calendar to read')
        return { windows: [at(ahead(3, 13.5), 90)], skipped: 0 }
    }
    if (command in answers) return structuredClone(answers[command])
    unexpected.push(command)
    return command.startsWith('list_') || command.endsWith('_list') ? [] : null
  }

  return {
    sessionId,
    /** The page this scenario's call is on. */
    path: scenario.seat === 'candidate' ? `/interview-call/${roomId}?cloud=${encodeURIComponent(cloud)}`
      : scenario.seat === 'tutoring' ? `/tutoring/${roomId}`
      : `${scenario.seat === 'panel' ? '/panel' : '/interviews'}/${sessionId}`,
    cloudInterviewId,
    cloud,
    people,
    invoke,
    transformCallback(callback?: (message: unknown) => void) {
      const id = nextCallback++
      if (callback) callbacks.set(id, callback)
      return id
    },
    unregisterCallback: (id: number) => callbacks.delete(id),
    unregisterListener: (event: string, id: number) => {
      listeners.set(event, (listeners.get(event) ?? []).filter(item => item !== id))
    },
    room: {
      emit,
      showVideo,
      setAudio,
      consent,
      /** The panel ends the room: the call stops and its record reads ended. */
      end() {
        inRoom = false
        room.status = 'ended'
        room.ended_at = new Date(startedAt + 30 * 60_000).toISOString()
      },
    },
    calls,
    sentConsent,
    unexpected,
    forbidden,
  }
}

const COLOURS = ['#2f5d50', '#5b3f8c', '#8c4a2f', '#2f4f8c', '#6b6b2f', '#8c2f5d']

/** A still frame for a participant's video: their colour and initials, as base64 JPEG. */
function placeholderFrame(person: CallParticipant): string {
  const canvas = document.createElement('canvas')
  canvas.width = 320
  canvas.height = 180
  const context = canvas.getContext('2d')!
  context.fillStyle = COLOURS[Number(person.id.slice(-1)) % COLOURS.length]!
  context.fillRect(0, 0, canvas.width, canvas.height)
  context.fillStyle = '#ffffff'
  context.font = '600 48px sans-serif'
  context.textAlign = 'center'
  context.textBaseline = 'middle'
  context.fillText(person.name.split(' ').map(part => part[0]).join(''), canvas.width / 2, canvas.height / 2)
  return canvas.toDataURL('image/jpeg', 0.8).replace(/^data:image\/jpeg;base64,/, '')
}
