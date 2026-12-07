import type { PanelInterview } from '@/composables/usePanel'
import type { InterviewBundle, InterviewSentScorecard } from '@/types'

const STORAGE_PREFIX = 'desktop-ui:interview-review:sent:'

export interface InterviewReviewFixtureOptions {
  mode?: 'panel' | 'own'
  offline?: boolean
  notFound?: boolean
}

const LONG_CRITERIA = [
  { id: 'c1', label: 'Structured communication across distributed engineering teams', status: 'covered' as const },
  { id: 'c2', label: 'Technical depth in distributed systems and failure recovery', status: 'covered' as const },
  { id: 'c3', label: 'Trade-off reasoning under latency and consistency constraints', status: 'partial' as const },
  { id: 'c4', label: 'Mentoring and growing engineers across career levels', status: 'covered' as const },
  { id: 'c5', label: 'Incident command and post-incident follow-through', status: 'not_covered' as const },
  { id: 'c6', label: 'Cross-functional product discovery and scope negotiation', status: 'covered' as const },
  { id: 'c7', label: 'Security, privacy, and data-minimisation judgement', status: 'partial' as const },
  { id: 'c8', label: 'Testing strategy and verification discipline in production', status: 'covered' as const },
  { id: 'c9', label: 'Roadmap planning and stakeholder alignment', status: 'partial' as const },
  { id: 'c10', label: 'Written design specifications and architectural clarity', status: 'covered' as const },
]

export function interviewReviewBackend(options: InterviewReviewFixtureOptions = {}) {
  const sessionId = 'review-seat-1'
  const isPanel = (options.mode ?? 'panel') === 'panel'
  const storageKey = `${STORAGE_PREFIX}${sessionId}`
  let sendCount = 0

  function readSent(): InterviewSentScorecard | null {
    try {
      const raw = sessionStorage.getItem(storageKey)
      return raw ? JSON.parse(raw) as InterviewSentScorecard : null
    } catch {
      return null
    }
  }

  function writeSent(sent: InterviewSentScorecard) {
    sessionStorage.setItem(storageKey, JSON.stringify(sent))
  }

  function currentBundle(): InterviewBundle {
    return {
      session: {
        id: sessionId,
        title: 'Engineering Manager · Demo Learner',
        objective: 'IFFTU interview',
        role_assessment_id: null,
        tutoring_session_id: null,
        status: 'completed',
        duration_minutes: 45,
        retention_days: 30,
        record_audio: false,
        record_video: false,
        sentinel_enabled: false,
        integrity_session_id: null,
        summary: 'Candidate explained concrete trade-offs on queue backpressure and team hand-offs.',
        conclusion: '',
        created_at: '2026-12-05T13:00:00Z',
        started_at: '2026-12-05T13:05:00Z',
        ended_at: '2026-12-05T13:50:00Z',
        expires_at: '2027-01-04T13:50:00Z',
      },
      participants: [
        {
          id: 'p-1',
          session_id: sessionId,
          peer_id: null,
          display_name: 'Asha',
          role: 'interviewer',
          pseudonym: 'Participant 1',
          consent_transcription: true,
          consent_audio_recording: false,
          consent_video_recording: false,
          consent_sentinel: false,
          consent_camera: false,
          consent_voice: false,
          consented_at: '2026-12-05T13:02:00Z',
          revoked_at: null,
          consent_source: 'own_device',
          member_id: null,
          this_device: false,
        },
        {
          id: 'p-2',
          session_id: sessionId,
          peer_id: null,
          display_name: 'Demo Learner',
          role: 'candidate',
          pseudonym: 'Participant 2',
          consent_transcription: true,
          consent_audio_recording: false,
          consent_video_recording: false,
          consent_sentinel: true,
          consent_camera: true,
          consent_voice: false,
          consented_at: '2026-12-05T13:03:00Z',
          revoked_at: null,
          consent_source: 'own_device',
          member_id: null,
          this_device: false,
        },
      ],
      criteria: LONG_CRITERIA.map((item, index) => ({
        id: item.id,
        session_id: sessionId,
        label: item.label,
        position: index,
        status: item.status,
        notes: null,
        follow_ups: [],
      })),
      transcript: [
        {
          id: 't-1',
          session_id: sessionId,
          participant_id: 'p-1',
          speaker_label: 'Asha',
          text: 'Walk me through a time you had to choose between throughput and tail latency.',
          start_ms: 65_000,
          end_ms: 72_000,
          is_final: true,
          confidence: 0.96,
          source: 'local_stt',
          created_at: '2026-12-05T13:06:05Z',
        },
        {
          id: 't-2',
          session_id: sessionId,
          participant_id: 'p-2',
          speaker_label: 'Demo Learner',
          text: 'We bounded the worker queue and shed non-urgent retries before p99 crossed 400 ms.',
          start_ms: 78_000,
          end_ms: 92_000,
          is_final: true,
          confidence: 0.94,
          source: 'remote_stt',
          created_at: '2026-12-05T13:06:18Z',
        },
      ],
      notes: [
        {
          id: 'n-1',
          session_id: sessionId,
          text: 'Specific numbers on queue depth and rollback criteria.',
          is_private: true,
          created_at: '2026-12-05T13:15:00Z',
          updated_at: '2026-12-05T13:15:00Z',
        },
      ],
      followups: [],
      panel_seat: isPanel
        ? { organization: 'IFFTU', sent_scorecard: readSent() }
        : null,
    }
  }

  const panelInterview: PanelInterview = {
    interviewId: 'cloud-int-1',
    organization: 'IFFTU',
    orgDomain: 'alexandria.ifftu.dev',
    roleLabel: 'Engineering Manager',
    status: 'accepted',
    chosenSlot: 1_790_000_000,
    candidate: { did: 'did:key:z6MkDemo', displayName: 'Demo Learner' },
    criteria: LONG_CRITERIA.map(item => item.label),
    me: { id: 'panelist-1', name: 'Asha' },
    panel: [{ id: 'panelist-1', name: 'Asha' }],
    room: { ticket: null, openingId: null, eventId: null, openedAt: null, expiresAt: null, live: false },
    candidateEvidence: [],
    integrity: {
      requested: true,
      results: [
        {
          outcome: 'clear',
          score: 94,
          startedAt: '2026-12-05T13:05:00Z',
          endedAt: '2026-12-05T13:50:00Z',
          snapshots: 12,
          camera: true,
          cameraCoverage: 96,
          flags: [],
          receivedAt: '2026-12-05T13:51:00Z',
        },
      ],
    },
  }

  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    if (command === 'interview_get') {
      return options.notFound ? null : currentBundle()
    }
    if (command === 'interview_panel_status') {
      if (!isPanel || options.offline) {
        throw new Error('this interview is not linked to an organisation\'s panel')
      }
      return panelInterview
    }
    if (command === 'interview_panel_scorecard') {
      sendCount++
      const sent: InterviewSentScorecard = {
        ratings: ((args?.ratings ?? []) as { criterion: string; rating: number | null }[]).map(item => ({
          ...item, coverage: LONG_CRITERIA.find(row => row.label === item.criterion)?.status ?? 'not_covered',
        })),
        recommendation: (args?.recommendation as InterviewSentScorecard['recommendation']) ?? 'yes',
        notes: String(args?.notes ?? '').trim(),
        sent_at: sendCount === 1 ? '2026-12-05T14:02:00Z' : '2026-12-05T14:30:00Z',
      }
      writeSent(sent)
      return sent
    }
    if (command === 'interview_generate_summary') {
      return currentBundle().session.summary ?? ''
    }
    if (command === 'interview_save_review') {
      return null
    }
    if (['list_settings', 'get_reputation'].includes(command)) return []
    if (['plugin:event|listen'].includes(command)) return 1
    if (['frontend_log'].includes(command)) return null
    throw new Error(`Unexpected interview review fixture IPC command: ${command}`)
  }

  return { sessionId, invoke }
}
