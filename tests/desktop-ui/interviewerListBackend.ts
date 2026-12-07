import type { InterviewBundle, InterviewSession, InterviewStatus } from '@/types'

function session(id: string, title: string, status: InterviewStatus): InterviewSession {
  return {
    id,
    title,
    objective: null,
    role_assessment_id: null,
    tutoring_session_id: null,
    status,
    duration_minutes: 45,
    retention_days: 30,
    record_audio: false,
    record_video: false,
    sentinel_enabled: true,
    integrity_session_id: null,
    summary: null,
    conclusion: null,
    created_at: '2026-12-01T09:00:00Z',
    started_at: status === 'live' || status === 'completed' ? '2026-12-02T10:00:00Z' : null,
    ended_at: status === 'completed' ? '2026-12-02T10:45:00Z' : null,
    expires_at: '2027-01-01T00:00:00Z',
  }
}

function makeBundle(
  s: InterviewSession,
  candidate: string,
  covered: number,
  total: number,
): InterviewBundle {
  return {
    session: s,
    participants: [
      {
        id: `${s.id}-c`,
        session_id: s.id,
        peer_id: null,
        display_name: candidate,
        role: 'candidate',
        pseudonym: `Participant-${s.id}`,
        consent_transcription: false,
        consent_audio_recording: false,
        consent_video_recording: false,
        consent_sentinel: false,
        consent_camera: false,
        consent_voice: false,
        consented_at: null,
        revoked_at: null,
        consent_source: null,
        member_id: null,
        this_device: false,
      },
    ],
    criteria: Array.from({ length: total }, (_, index) => ({
      id: `${s.id}-crit-${index}`,
      session_id: s.id,
      label: `Criterion ${index + 1}`,
      position: index,
      status: index < covered ? 'covered' : 'not_covered',
      notes: null,
      follow_ups: [],
    })),
    transcript: [],
    notes: [],
    followups: [],
  }
}

export interface InterviewerListOptions {
  empty?: boolean
  hold?: boolean
}

/** An in-memory interview backend for the interviewer list desktop-UI spec. */
export function interviewerListBackend(options: InterviewerListOptions = {}) {
  let bundles: InterviewBundle[] = options.empty
    ? []
    : [
        makeBundle(session('draft-1', 'Frontend architecture', 'draft'), 'Amina Patel', 0, 2),
        makeBundle(session('ready-1', 'Backend systems', 'ready'), 'Jonas Berg', 0, 3),
        makeBundle(session('live-1', 'Product design', 'live'), 'Mei Lin', 1, 2),
        makeBundle(session('done-1', 'Data engineering', 'completed'), 'Omar Haddad', 2, 2),
      ]

  let releaseList: () => void = () => undefined
  const gate = options.hold
    ? new Promise<void>((resolve) => { releaseList = resolve })
    : Promise.resolve()

  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    switch (command) {
      case 'interview_purge_expired':
        return 0
      case 'interview_list':
        await gate
        return structuredClone(bundles.map(b => b.session))
      case 'interview_get': {
        const id = String(args?.id ?? '')
        const found = bundles.find(b => b.session.id === id) ?? null
        return structuredClone(found)
      }
      case 'interview_delete': {
        const id = String(args?.id ?? '')
        bundles = bundles.filter(b => b.session.id !== id)
        return undefined
      }
      case 'list_role_assessments':
        return []
      default:
        throw new Error(`Unexpected interviewer-list fixture IPC command: ${command}`)
    }
  }

  return { invoke, release: () => releaseList() }
}
