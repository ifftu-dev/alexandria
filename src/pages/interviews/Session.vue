<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useInterviews } from '@/composables/useInterviews'
import { useLocalSpeechRecognition } from '@/composables/useLocalSpeechRecognition'
import { usePanel, type PanelInterview } from '@/composables/usePanel'
import { usePlatform } from '@/composables/usePlatform'
import { useSentinel } from '@/composables/useSentinel'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useCallDevices } from '@/composables/useCallDevices'
import { openCameraPreview } from '@/utils/callCamera'
import InterviewLobby from '@/components/interviews/InterviewLobby.vue'
import InterviewConsentRows from '@/components/interviews/InterviewConsentRows.vue'
import { recordedChoices } from '@/utils/interviewConsent'
import CallDevicePicker from '@/components/live/CallDevicePicker.vue'
import SentinelLiveIndicator from '@/components/integrity/SentinelLiveIndicator.vue'
import InterviewSignalFeed, { type SignalFeedEntry } from '@/components/integrity/InterviewSignalFeed.vue'
import { useInterviewSignals } from '@/composables/useInterviewSignals'
import { answerConcerns } from '@/utils/sentinel/interviewFeed'
import { LiveDiagnosticsModal, LiveParticipantTile, LiveSessionControls } from '@/components/live'
import CallShell from '@/components/live/shell/CallShell.vue'
import CallStage from '@/components/live/shell/CallStage.vue'
import CallStatusStrip from '@/components/live/shell/CallStatusStrip.vue'
import { useAndroidBack } from '@/composables/useAndroidBack'
import { callSurface } from '@/utils/callKinds'
import PanelIntegrity from '@/components/organisations/PanelIntegrity.vue'
import { AppAlert, AppButton, AppModal, AppTextarea, ConfirmDialog } from '@/components/ui'
import type {
  DeviceList,
  InterviewConsentRequest,
  InterviewCriterion,
  InterviewCriterionStatus,
  InterviewFollowup,
  InterviewParticipant,
  InterviewConsentMessage,
  InterviewSignalMessage,
  TutoringTranscriptMessage,
} from '@/types'
import { errorMessage } from '@/utils/errorMessage'

const route = useRoute()
const { t } = useI18n()
const router = useRouter()
const interviewId = computed(() => String(route.params.id))
// A seat on an organisation's panel lives under /panel, which a learner
// account can open without instructor mode; a local interview under /interviews.
const basePath = computed(() => (route.path.startsWith('/panel') ? '/panel' : '/interviews'))
// A panel seat and the in-person assistant are different kinds of call; both
// belong to this interview, which is where the mini window brings you back.
const lobby = ref<InstanceType<typeof InterviewLobby> | null>(null)
const media = ref({ camera: true, microphone: true })
const initialLoad = ref(true)
const starting = ref(false)
let mounted = true
const callContext = computed(() => ({
  kind: route.path.startsWith('/panel') ? 'interview_panel' : 'interview_assistant',
  contextId: interviewId.value,
  media: { ...media.value },
} as const))
const panelApi = usePanel()
const panel = ref<PanelInterview | null>(null)
const panelError = ref<string | null>(null)

const {
  activeInterview,
  loading,
  error,
  getInterview,
  setStatus,
  recordConsent,
  receiveConsent,
  appendTranscript,
  recommendFollowups,
  followupsForSignal,
  setCriterionFollowups,
  setFollowupStatus,
  setCriterion,
  saveNote,
  generateSummary,
} = useInterviews()
const signals = useInterviewSignals()
/** The candidate's live signals, newest first. */
const signalEntries = ref<SignalFeedEntry[]>([])
/** The criterion each question marked on this device was about. */
const questionCriteria = new Map<string, string | null>()
let stopSignals: (() => void) | null = null
let stopConsent: (() => void) | null = null
const followupDrafts = ref<Record<string, string>>({})
const SIGNAL_ENTRIES = 20
type AuthoredCriterion = Pick<Readonly<InterviewCriterion>, 'id'> & { follow_ups: readonly string[] }
const tutoring = useTutoringRoom()
const callDevices = useCallDevices()
const deviceChoice = callDevices.choice
const showCallDevices = ref(false)
const sentinel = useSentinel()
const speech = useLocalSpeechRecognition()
const { isMobilePlatform, isIOS } = usePlatform()

const showConsent = ref(false)
const consentParticipant = ref<InterviewParticipant | null>(null)
/** `own` for this device's seat; `handOver` for someone answering on this device. */
const consentMode = ref<'own' | 'handOver'>('own')
const consentDraft = ref<InterviewConsentRequest>({
  consent_transcription: false,
  consent_audio_recording: false,
  consent_video_recording: false,
  consent_sentinel: false,
  consent_camera: false,
  consent_voice: false,
})
const confirmEnd = ref(false)
const showDiagnostics = ref(false)
const showSentinelDebug = ref(false)
const showAudioDevices = ref(false)
const diagnostics = ref<Record<string, unknown> | null>(null)
const availableDevices = ref<DeviceList | null>(null)
const selectedMic = ref<string | null>(null)
const selectedOutput = ref<string | null>(null)
const selectedSpeakerId = ref('')
const manualTranscript = ref('')
const privateNote = ref('')
const chatInput = ref('')
const sessionStartedAt = ref(0)
const elapsedSeconds = ref(0)
const selfVideo = ref<HTMLVideoElement | null>(null)
const selfStream = ref<MediaStream | null>(null)
let elapsedTimer: number | null = null
let gazeTimer: number | null = null
let faceTimer: number | null = null
let gazeInFlight = false
const processedRemoteTranscript = new Set<string>()
const unassignedRemoteCount = ref(0)

const session = computed(() => activeInterview.value?.session ?? null)
const participants = computed(() => activeInterview.value?.participants ?? [])
const candidate = computed(() => participants.value.find(item => item.role === 'candidate') ?? null)
const interviewer = computed(() => participants.value.find(item => item.role === 'interviewer') ?? null)
const selectedSpeaker = computed(() => participants.value.find(item => item.id === selectedSpeakerId.value) ?? null)
const isLive = computed(() => session.value?.status === 'live')
const tutoringActive = computed(() => !!session.value?.tutoring_session_id
  && tutoring.sessionStatus.value?.session_id === session.value.tutoring_session_id)
const peers = computed(() => tutoring.sessionStatus.value?.peers ?? [])
const selfSpeaking = computed(() => tutoring.sessionStatus.value?.self_speaking === true)
const speakingTiles = computed(() => [...peers.value.map(peer => peer.speaking), selfSpeaking.value])
const transcript = computed(() => activeInterview.value?.transcript ?? [])
const suggestions = computed(() => activeInterview.value?.followups.filter(item => item.status === 'suggested') ?? [])
const criteria = computed(() => activeInterview.value?.criteria ?? [])
// Each person answers their own choices on their own device; this device
// answers only for its own seat (and, in person, on a hand-over step).
const isPanelSeat = computed(() => callContext.value.kind === 'interview_panel')
const ownSeat = computed(() => participants.value.find(item => item.this_device) ?? null)
// Start follows the interviewer's own choices. Without an own seat on the
// record, every participant's choices are needed.
const ownReady = computed(() => ownSeat.value
  ? ownSeat.value.consented_at !== null
  : participants.value.every(participant => participant.consented_at !== null))
/** Everyone else whose choices have not arrived; their capabilities stay off. */
const outstanding = computed(() => participants.value.filter(item => item.id !== ownSeat.value?.id && !item.consented_at))
// A panel seat's room can only be handed to the candidate once they have
// accepted; Cloud refuses it before then, so the call would run for nobody.
const awaitingCandidate = computed(() => !!panel.value && panel.value.status !== 'accepted' && !panel.value.room.ticket)
// Ask Cloud again while waiting, so Start turns on when the candidate accepts.
let panelRefresh: ReturnType<typeof setInterval> | null = null
watch(awaitingCandidate, (waiting) => {
  if (waiting && !panelRefresh) {
    panelRefresh = setInterval(() => {
      const id = session.value?.id
      if (!id) return
      void panelApi.status(id).then((current) => {
        if (session.value?.id === id) panel.value = current
      }).catch(() => undefined)
    }, 5000)
  } else if (!waiting && panelRefresh) {
    clearInterval(panelRefresh)
    panelRefresh = null
  }
})
// The candidate's own voice choice, as their device sent it. Recording,
// camera consent and arriving signals are separate facts.
const candidateAllowsVoice = computed(() => {
  const person = candidate.value
  return !!person?.consented_at && !person.revoked_at && person.consent_voice === true
})
const canCaption = computed(() => speech.listening.value || (!!selectedSpeaker.value?.consent_transcription
  && !selectedSpeaker.value.revoked_at && speech.locallyAvailable.value))
const surface = computed(() => callSurface(callContext.value.kind, candidateAllowsVoice.value))
const currentCriterionId = ref<string>()
const peekIndex = computed(() => Math.max(0, criteria.value.findIndex(item => item.id === currentCriterionId.value)))
const peekCriterion = computed(() => criteria.value[peekIndex.value])
function moveCriterion(step: number) {
  currentCriterionId.value = criteria.value[peekIndex.value + step]?.id
}
const guideList = ref<HTMLElement>()
watch(guideList, list => {
  if (peekIndex.value > 0) list?.querySelector('[aria-current="true"]')?.scrollIntoView({ block: 'nearest' })
}, { flush: 'post' })
const guideGroups = computed(() => {
  const groups = criteria.value.map(criterion => ({
    criterion, suggestions: suggestions.value.filter(item => item.criterion_id === criterion.id),
  }))
  const other = suggestions.value.filter(item => !criteria.value.some(criterion => criterion.id === item.criterion_id))
  return [...groups, ...(other.length ? [{ criterion: null, suggestions: other }] : [])]
})
function hasActiveCall() {
  return isLive.value && tutoringActive.value
}
function requestEnd() {
  confirmEnd.value = true
}
useAndroidBack(hasActiveCall, requestEnd)

if (isIOS) {
  function guardCallNavigation() {
    if (!hasActiveCall()) return true
    requestEnd()
    return false
  }
  onBeforeRouteLeave(guardCallNavigation)
  onBeforeRouteUpdate((to, from) => to.params.id === from.params.id || guardCallNavigation())
}

function goBack() {
  if (router.options.history.state.back) router.back()
  else void router.push('/interviews')
}
const connectionQuality = computed(() => {
  if (!tutoringActive.value) return 'reconnecting'
  const connected = peers.value.filter(peer => peer.connected).length
  if (connected === peers.value.length) return 'good'
  if (connected > 0) return 'unstable'
  return 'reconnecting'
})
const formattedDuration = computed(() => {
  const hours = Math.floor(elapsedSeconds.value / 3600)
  const minutes = Math.floor((elapsedSeconds.value % 3600) / 60)
  const seconds = elapsedSeconds.value % 60
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${String(seconds).padStart(2, '0')}`
    : `${minutes}:${String(seconds).padStart(2, '0')}`
})

onMounted(async () => {
  const bundle = await getInterview(interviewId.value).catch(() => null)
  if (!mounted) return
  if (!bundle) {
    initialLoad.value = false
    return
  }
  selectedSpeakerId.value = bundle.participants.find(item => item.role === 'candidate')?.id
    ?? bundle.participants[0]?.id
    ?? ''
  if (bundle.notes[0]) privateNote.value = bundle.notes[0].text
  panel.value = await panelApi.status(bundle.session.id).catch(() => null)
  if (!mounted) return
  initialLoad.value = false
  // On a panel seat the candidate is on their own device, so this
  // microphone is the panelist's.
  if (panel.value) {
    selectedSpeakerId.value = bundle.participants.find(item => item.role === 'interviewer')?.id ?? selectedSpeakerId.value
  }
  await tutoring.setupEventListeners()
  if (!mounted) return
  const unsubscribe = await signals.onSignal(onInterviewSignal)
  if (!mounted) {
    unsubscribe()
    return
  }
  stopSignals = unsubscribe
  const unsubscribeConsent = await signals.onConsent(onConsentArrived)
  if (!mounted) {
    unsubscribeConsent()
    return
  }
  stopConsent = unsubscribeConsent
  await tutoring.refreshStatus()
  if (!mounted) return
  if (bundle.session.status === 'live') {
    tutoring.startPolling(2000)
    sessionStartedAt.value = bundle.session.started_at
      ? new Date(bundle.session.started_at).getTime()
      : Date.now()
    startElapsedTimer()
  }
})

onUnmounted(() => {
  mounted = false
  stopSignals?.()
  stopSignals = null
  stopConsent?.()
  stopConsent = null
  if (panelRefresh) clearInterval(panelRefresh)
  speech.stop()
  stopSelfPreview()
  stopSentinelCameraLoops()
  if (elapsedTimer) window.clearInterval(elapsedTimer)
})

// The self view follows the published camera: off with the camera, off while
// the screen is shared (the JPEG self frame shows the screen then), and
// reopened when the camera is switched.
watch(
  () => {
    const status = tutoring.sessionStatus.value
    return isLive.value && tutoringActive.value && status?.video_enabled && !status.screen_sharing ? (status.camera_name ?? null) : null
  },
  (camera) => {
    stopSelfPreview()
    if (camera) void startSelfPreview()
  },
)

watch(selfVideo, () => {
  if (selfVideo.value && selfStream.value) {
    selfVideo.value.srcObject = selfStream.value
    selfVideo.value.play().catch(() => undefined)
  }
})

watch(() => tutoring.transcriptMessages.value, (messages) => {
  for (const message of messages) {
    if (message.sender === 'self') continue
    const key = `${message.sender}:${message.timestamp}:${message.text}`
    if (processedRemoteTranscript.has(key)) continue
    processedRemoteTranscript.add(key)
    persistRemoteTranscript(message).catch(() => { unassignedRemoteCount.value += 1 })
  }
})

function startElapsedTimer() {
  if (elapsedTimer) window.clearInterval(elapsedTimer)
  const update = () => { elapsedSeconds.value = Math.max(0, Math.floor((Date.now() - sessionStartedAt.value) / 1000)) }
  update()
  elapsedTimer = window.setInterval(update, 1000)
}

function openConsent(participant: InterviewParticipant, mode: 'own' | 'handOver') {
  consentParticipant.value = participant
  consentMode.value = mode
  consentDraft.value = {
    consent_transcription: participant.consent_transcription,
    consent_audio_recording: participant.consent_audio_recording,
    consent_video_recording: participant.consent_video_recording,
    consent_sentinel: participant.consent_sentinel,
    consent_camera: participant.consent_camera,
    consent_voice: participant.consent_voice,
  }
  showConsent.value = true
}

async function saveConsent() {
  if (!consentParticipant.value) return
  const own = consentParticipant.value.id === ownSeat.value?.id
  await recordConsent(consentParticipant.value.id, consentDraft.value)
  showConsent.value = false
  if (own && tutoringActive.value) await announceOwnChoices()
}

/** Tell the rest of the panel this seat's own choices, once in the call. */
async function announceOwnChoices() {
  const seat = ownSeat.value
  if (!isPanelSeat.value || !seat?.member_id || !seat.consented_at) return
  await signals.sendConsent({ panelist: { member_id: seat.member_id } }, recordedChoices(seat))
    .catch(cause => console.warn('[interview] own choices not sent', errorMessage(cause)))
}

/** Choices a participant's own device sent: record them against that participant. */
function onConsentArrived(message: InterviewConsentMessage) {
  const id = session.value?.id
  if (!id) return
  receiveConsent(id, message.sender)
    .catch(cause => console.warn('[interview] choices not recorded', errorMessage(cause)))
}

/** Join the panel's room if a panelist already opened it, else open it and
 *  hand Cloud the ticket so the rest of the panel and the candidate can join. */
async function enterPanelRoom(title: string, name: string) {
  if (!session.value) throw new Error(t('interviews.common.notFound'))
  panelError.value = null
  const id = session.value.id
  let current = await panelApi.status(id)
  // One reconciliation after a concurrent winner; never update a CAS guard
  // merely to overwrite another panelist's live room.
  for (let attempt = 0; attempt < 2; attempt++) {
    panel.value = current
    if (current.status !== 'accepted') throw new Error(t('interviews.panel.notAccepted'))
    if (current.room.live && current.room.ticket && current.room.openingId) {
      let joined = false
      try {
        const room = await tutoring.joinRoom(current.room.ticket, title, name, deviceChoice.camera, deviceChoice.mic, deviceChoice.speaker, callContext.value)
        joined = true
        panel.value = await panelApi.setRoom(id, current.room.ticket, room.id, current.room.openingId, null)
        return room
      } catch (cause) {
        if (joined) await tutoring.leaveRoom()
        const message = errorMessage(cause)
        if (!/^SESSION_(UNAVAILABLE|ENDED)/.test(message) && !/\b409\b/.test(message)) throw cause
        current = await panelApi.status(id)
        panel.value = current
        // Reachability failure does not grant authority to evict the remaining
        // panel. Cloud will allow replacement only after their leases expire.
        if (current.room.live) throw cause
        tutoring.clearError()
      }
    }
    const room = await tutoring.createRoom(title, name, deviceChoice.camera, deviceChoice.mic, deviceChoice.speaker, callContext.value)
    try {
      if (!room.ticket) throw new Error(t('interviews.panel.noRoomTicket'))
      panel.value = await panelApi.setRoom(id, room.ticket, room.id, null, current.room.openingId)
      return room
    } catch (cause) {
      await tutoring.leaveRoom()
      const message = errorMessage(cause)
      if (!/\b409\b/.test(message) || attempt !== 0) throw cause
      current = await panelApi.status(id)
    }
  }
  throw new Error(t('interviews.panel.roomChanged'))
}

async function startInterview() {
  if (!session.value || starting.value || !ownReady.value || awaitingCandidate.value) return
  starting.value = true
  lobby.value?.stop()
  const title = t('interviews.call.roomTitle', { title: session.value.title })
  const name = interviewer.value?.display_name ?? t('interviews.shell.interviewer')
  try {
    const room = panel.value
      ? await enterPanelRoom(title, name)
      : await tutoring.createRoom(title, name, deviceChoice.camera, deviceChoice.mic, deviceChoice.speaker, callContext.value)
    // Sentinel observes this conductor device. Prefer its interviewer.
    const monitorParticipant = interviewer.value ?? candidate.value
    if (session.value.sentinel_enabled && monitorParticipant?.consent_sentinel) {
      await sentinel.start(null, monitorParticipant.consent_camera, 'interview')
    }
    await setStatus(session.value.id, 'live', room.id, sentinel.getSessionId() ?? undefined)
    await announceOwnChoices()
    sessionStartedAt.value = Date.now()
    startElapsedTimer()
    tutoring.startPolling(2000)
    if (tutoring.sessionStatus.value?.video_enabled) await startSelfPreview()
  } catch (cause) {
    panelError.value = errorMessage(cause)
  } finally {
    starting.value = false
  }
}

async function endInterview() {
  speech.stop()
  stopSelfPreview()
  stopSentinelCameraLoops()
  if (sentinel.isActive.value) await sentinel.stop()
  if (tutoringActive.value) await tutoring.leaveRoom()
  if (session.value) {
    await setStatus(session.value.id, 'completed')
    await generateSummary(session.value.id)
    await router.push(`${basePath.value}/${session.value.id}/review`)
  }
}

async function startSelfPreview() {
  if (selfStream.value || isMobilePlatform) return
  // Open the camera the call is publishing, not the system default, so the
  // self view shows what the panel and candidate see.
  const cameraName = tutoring.sessionStatus.value?.camera_name
  try {
    const stream = await openCameraPreview(cameraName)
    if (!stream) return
    if (!mounted || !isLive.value || selfStream.value || tutoring.sessionStatus.value?.camera_name !== cameraName) {
      for (const track of stream.getTracks()) track.stop()
      return
    }
    selfStream.value = stream
    sentinel.reportCameraDevice(stream.getVideoTracks?.()[0]?.label ?? null)
    await nextTick()
    if (selfVideo.value) {
      selfVideo.value.srcObject = stream
      await selfVideo.value.play().catch(() => undefined)
    }
    if (sentinel.cameraOptedIn.value) startSentinelCameraLoops()
  } catch {
    // The camera may not open twice on this system; the call's own JPEG self
    // frame remains the visual fallback and non-camera signals continue.
  }
}

function stopSelfPreview() {
  if (selfStream.value) {
    for (const track of selfStream.value.getTracks()) track.stop()
  }
  selfStream.value = null
  if (selfVideo.value) selfVideo.value.srcObject = null
}

function startSentinelCameraLoops() {
  if (gazeTimer || faceTimer) return
  gazeTimer = window.setInterval(() => {
    if (!selfVideo.value || gazeInFlight) return
    gazeInFlight = true
    sentinel.scoreGaze(selfVideo.value).finally(() => { gazeInFlight = false })
  }, 1500)
  faceTimer = window.setInterval(() => {
    if (selfVideo.value) sentinel.verifyFace(selfVideo.value)
  }, 3000)
}

function stopSentinelCameraLoops() {
  if (gazeTimer) window.clearInterval(gazeTimer)
  if (faceTimer) window.clearInterval(faceTimer)
  gazeTimer = null
  faceTimer = null
  gazeInFlight = false
}

async function addTranscriptText(text: string, source: 'local_stt' | 'manual', confidence?: number) {
  const speaker = selectedSpeaker.value
  if (!speaker || !speaker.consent_transcription || !text.trim()) return
  const segment = await appendTranscript({
    session_id: interviewId.value,
    participant_id: speaker.id,
    speaker_label: speaker.display_name,
    text: text.trim(),
    start_ms: elapsedSeconds.value * 1000,
    end_ms: elapsedSeconds.value * 1000,
    is_final: true,
    confidence,
    source,
  })
  if (source === 'local_stt') {
    await tutoring.sendTranscript(text.trim(), confidence)
  }
  await recommendFollowups(interviewId.value, segment.id)
}

async function persistRemoteTranscript(message: TutoringTranscriptMessage) {
  const eligible = participants.value.filter(item => item.consent_transcription && !item.revoked_at)
  const normalizedName = message.sender_name?.trim().toLocaleLowerCase()
  const participant = eligible.find(item => item.peer_id === message.sender)
    ?? eligible.find(item => normalizedName && item.display_name.trim().toLocaleLowerCase() === normalizedName)
    ?? (eligible.length === 1 ? eligible[0] : undefined)
  if (!participant) throw new Error('Remote transcript speaker could not be matched to a consenting participant')
  const relativeTime = Math.max(0, message.timestamp - sessionStartedAt.value)
  const segment = await appendTranscript({
    session_id: interviewId.value,
    participant_id: participant.id,
    speaker_label: participant.display_name,
    text: message.text,
    start_ms: relativeTime,
    end_ms: relativeTime,
    is_final: true,
    confidence: message.confidence ?? undefined,
    source: 'remote_stt',
  })
  await recommendFollowups(interviewId.value, segment.id)
}

function toggleTranscription() {
  if (speech.listening.value) {
    speech.stop()
    return
  }
  const speaker = selectedSpeaker.value
  if (!speaker?.consent_transcription || speaker.revoked_at) return
  speech.start((segment) => {
    if (segment.isFinal) addTranscriptText(segment.text, 'local_stt', segment.confidence).catch(() => undefined)
  })
}

async function submitManualTranscript() {
  const text = manualTranscript.value
  manualTranscript.value = ''
  await addTranscriptText(text, 'manual')
}

async function savePrivateNote() {
  if (!privateNote.value.trim()) return
  await saveNote(interviewId.value, privateNote.value, activeInterview.value?.notes[0]?.id)
}

/**
 * A signal from the candidate's app: show it, and when an answer carries a
 * concern, suggest a follow-up for the criterion its question was about.
 */
function onInterviewSignal(message: InterviewSignalMessage) {
  const signal = message.signal
  const answer = typeof signal === 'object' && 'answer' in signal ? signal.answer : null
  if (!answer && signal !== 'second_voice') return
  const concerns = answer ? answerConcerns(answer) : []
  signalEntries.value = [
    {
      key: `${message.sender}:${message.timestamp}:${signalEntries.value.length}`,
      at: message.timestamp,
      sender: message.sender_name ?? message.sender.slice(0, 8),
      answer,
      concerns,
    },
    ...signalEntries.value,
  ].slice(0, SIGNAL_ENTRIES)
  const id = session.value?.id
  if (!answer || !concerns[0] || !id) return
  const criterionId = questionCriteria.get(answer.question_id) ?? null
  followupsForSignal(id, criterionId, concerns[0]).catch(() => undefined)
}

/** Tell the candidate's app a question is being asked, so it can time the answer. */
async function askQuestion(questionId: string, criterionId: string | null) {
  questionCriteria.set(questionId, criterionId)
  await signals.send({ question: { question_id: questionId } }).catch(() => undefined)
}

async function askFollowup(followup: InterviewFollowup) {
  await askQuestion(followup.id, followup.criterion_id)
  await setFollowupStatus(followup.id, 'asked')
}

function markQuestion() {
  void askQuestion(`q${Date.now().toString(36)}`, null)
}

/** When the panel last marked a live segment done on this seat. */
const liveMarkedAt = ref<number | null>(null)

/**
 * Tell the candidate's app an unscripted live segment was completed, so its
 * integrity check records a live verification. Only a panel seat is an
 * interview held in Alexandria; the candidate's app checks that too.
 */
async function markLiveSegment() {
  if (!panel.value) return
  const at = Date.now()
  try {
    await signals.send({ live_segment: { segment_id: `live${at.toString(36)}` } })
    liveMarkedAt.value = at
  } catch {
    // Not in a call: nothing was marked.
  }
}

async function addAuthoredFollowup(criterion: AuthoredCriterion) {
  const question = followupDrafts.value[criterion.id]?.trim()
  if (!question) return
  await setCriterionFollowups(criterion.id, [...criterion.follow_ups, question])
  followupDrafts.value = { ...followupDrafts.value, [criterion.id]: '' }
}

async function removeAuthoredFollowup(criterion: AuthoredCriterion, index: number) {
  await setCriterionFollowups(criterion.id, criterion.follow_ups.filter((_, i) => i !== index))
}

async function cycleCriterion(id: string, current: InterviewCriterionStatus) {
  currentCriterionId.value = id
  const next: InterviewCriterionStatus = current === 'not_covered'
    ? 'partial'
    : current === 'partial' ? 'covered' : 'not_covered'
  await setCriterion(id, next)
  await recommendFollowups(interviewId.value)
}

async function sendChat() {
  const text = chatInput.value.trim()
  if (!text) return
  chatInput.value = ''
  await tutoring.sendChat(text)
}

async function openDebug() {
  diagnostics.value = await tutoring.getDiagnostics()
  showDiagnostics.value = true
}

async function openAudioDevices() {
  availableDevices.value = await tutoring.listDevices()
  selectedMic.value = availableDevices.value.selected_audio_input
    ?? availableDevices.value.audio_inputs.find(item => item.is_default)?.id
    ?? availableDevices.value.audio_inputs[0]?.id
    ?? null
  selectedOutput.value = availableDevices.value.selected_audio_output
    ?? availableDevices.value.audio_outputs.find(item => item.is_default)?.id
    ?? availableDevices.value.audio_outputs[0]?.id
    ?? null
  showAudioDevices.value = true
}

async function openCallDevices() {
  await callDevices.refresh().catch(() => undefined)
  showCallDevices.value = true
}

async function applyAudioDevices() {
  await tutoring.setAudioDevices(selectedMic.value, selectedOutput.value)
  showAudioDevices.value = false
}

function participantInitials(name: string) {
  return name.split(/\s+/).map(part => part[0]).filter(Boolean).slice(0, 2).join('').toUpperCase()
}

function formatTime(ms: number) {
  const total = Math.floor(ms / 1000)
  return `${String(Math.floor(total / 60)).padStart(2, '0')}:${String(total % 60).padStart(2, '0')}`
}
</script>

<template>
  <div
    v-if="!initialLoad && session?.id === interviewId"
    class="flex h-full min-h-0 flex-1 flex-col bg-background"
    :class="isLive ? 'overflow-hidden' : 'overflow-y-auto'"
  >
    <AppAlert v-if="error || tutoring.lastError.value || panelError" variant="error" class="m-3">{{ error || tutoring.lastError.value || panelError }}</AppAlert>

    <main v-if="!isLive" class="mx-auto w-full max-w-[1200px] space-y-4 p-4 pb-28 sm:p-6">
      <AppButton variant="ghost" class="min-h-11" @click="goBack">{{ $t('common.actions.back') }}</AppButton>
      <InterviewLobby ref="lobby" v-model:media="media" :devices="callDevices.devices.value" :choice="deviceChoice" :refresh-devices="callDevices.refresh" :busy="starting"
        @device-change="value => Object.assign(deviceChoice, value)" @audio-only="startInterview">
        <template #details>
          <h1 class="text-xl font-semibold">{{ session?.title }}</h1>
          <p class="text-sm">{{ participants.map(person => person.display_name).join(' · ') }}</p>
          <p class="text-sm text-muted-foreground">
            {{ panel?.chosenSlot ? new Date(panel.chosenSlot * 1000).toLocaleString() : $t('tutoring.lobby.unscheduled') }} ·
            {{ $t('interviews.index.minutes', { count: session?.duration_minutes }) }}
          </p>
          <h2 class="mt-2 text-sm font-semibold">{{ $t('interviews.consent.title') }}</h2>
          <p class="text-xs text-muted-foreground">{{ $t(isPanelSeat ? 'interviews.consent.ownDeviceNote' : 'interviews.consent.handOverNote') }}</p>
          <InterviewConsentRows class="mt-1" :participants="participants" :panel-seat="isPanelSeat" :sentinel-enabled="!!session?.sentinel_enabled"
            :own-id="ownSeat?.id ?? null" @own="person => openConsent(person, 'own')" @hand-over="person => openConsent(person, 'handOver')" />
        </template>
        <template #action>
          <p v-if="awaitingCandidate || !ownReady || outstanding.length" id="start-reason" class="mb-1 space-y-0.5 text-sm text-muted-foreground">
            <span v-if="awaitingCandidate" class="block">{{ $t('interviews.panel.notAccepted') }}</span>
            <template v-else>
              <span v-if="ownSeat && !ownReady" class="block">{{ $t('interviews.consent.ownFirst') }}</span>
              <span v-if="candidate && !candidate.consented_at" class="block">{{ $t('tutoring.lobby.waitingChoices') }}</span>
              <span v-if="outstanding.length" class="block">{{ $t('interviews.consent.outstanding') }} {{ outstanding.map(person => person.display_name).join(', ') }}</span>
            </template>
          </p>
          <AppButton class="min-h-11 w-full" data-testid="start-interview" :loading="loading || starting"
            :aria-describedby="awaitingCandidate || !ownReady || outstanding.length ? 'start-reason' : undefined"
            :disabled="!ownReady || awaitingCandidate" @click="startInterview">{{ $t('interviews.session.start') }}</AppButton>
        </template>
        <template #privacy>
          <p class="text-xs text-muted-foreground">{{ $t('interviews.session.localRecord') }} {{ $t('interviews.session.notGossiped') }}
            {{ $t('interviews.session.expires', { date: new Date(session?.expires_at ?? '').toLocaleDateString() }) }}</p>
        </template>
      </InterviewLobby>
      <section data-testid="prepare" class="space-y-3">
        <h2 class="text-lg font-semibold">{{ $t('tutoring.lobby.prepare') }}</h2>
        <section v-if="panel" class="card p-4" data-testid="panel-brief">
          <p class="text-xs font-semibold uppercase tracking-[0.14em] text-primary">{{ $t('interviews.panel.forOrg', { org: panel.organization }) }}</p>
          <h2 class="mt-1 text-base font-semibold text-foreground">{{ panel.roleLabel }} · {{ panel.candidate.displayName || $t('interviews.panel.candidate') }}</h2>
          <p class="mt-1 text-sm text-muted-foreground">
            <span v-if="panel.chosenSlot">{{ new Date(panel.chosenSlot * 1000).toLocaleString() }} · </span>
            {{ $t('interviews.panel.panelists', { names: panel.panel.map(member => member.name).join(', ') }) }}
          </p>
          <p class="mt-1 text-sm text-muted-foreground">
            {{ panel.room.ticket ? $t('interviews.panel.roomOpen') : awaitingCandidate ? $t('interviews.panel.notAccepted') : $t('interviews.panel.roomClosed') }}
          </p>
          <!-- The scorecard is reached at the end of the call; this is the way to it
               for a conversation the panel held some other way. -->
          <AppButton class="mt-3 min-h-11" variant="outline" data-testid="panel-scorecard" @click="router.push(`${basePath}/${interviewId}/review`)">
            {{ $t('interviews.panel.writeScorecard') }}
          </AppButton>
          <PanelIntegrity v-if="panel.integrity" :integrity="panel.integrity" class="mt-3" />
          <div v-if="panel.candidateEvidence.length" class="mt-3">
            <p class="text-xs font-medium text-muted-foreground">{{ $t('interviews.panel.evidence') }}</p>
            <ul class="mt-1 flex flex-wrap gap-2">
              <li v-for="skill in panel.candidateEvidence" :key="skill.skillId" class="rounded-full border border-border px-2.5 py-0.5 text-xs text-foreground">
                {{ skill.name }} · {{ $t('interviews.panel.score', { level: skill.level }) }}
              </li>
            </ul>
          </div>
        </section>
        <div class="card p-5">
          <div class="flex items-center justify-between">
            <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.session.criteria') }}</h2>
            <span class="text-xs text-muted-foreground">{{ $t('interviews.session.criteriaHint') }}</span>
          </div>
          <div class="mt-4 grid gap-2 sm:grid-cols-2">
            <div v-for="(criterion, index) in criteria" :key="criterion.id" class="rounded-lg border border-border px-3 py-2.5">
              <div class="flex items-center gap-3">
                <span class="font-mono text-xs text-muted-foreground">{{ String(index + 1).padStart(2, '0') }}</span>
                <span class="text-sm text-foreground">{{ criterion.label }}</span>
              </div>
              <p class="mt-2 text-xs font-medium text-muted-foreground">{{ $t('interviews.session.authoredFollowups') }}</p>
              <ul class="mt-1 space-y-1">
                <li v-for="(question, i) in criterion.follow_ups" :key="question" class="flex items-start justify-between gap-2 text-xs text-foreground">
                  <span>{{ question }}</span>
                  <button class="min-h-11 min-w-11 shrink-0 px-2 text-xs text-muted-foreground hover:text-destructive" @click="removeAuthoredFollowup(criterion, i)">{{ $t('interviews.session.removeFollowup') }}</button>
                </li>
              </ul>
              <form class="mt-1.5 flex gap-1.5" @submit.prevent="addAuthoredFollowup(criterion)">
                <input v-model="followupDrafts[criterion.id]" class="input min-h-11 min-w-0 flex-1 py-2 text-xs" :placeholder="$t('interviews.session.followupPlaceholder')" maxlength="500">
                <AppButton type="submit" class="min-h-11" size="xs" variant="outline" :disabled="!followupDrafts[criterion.id]?.trim()">{{ $t('interviews.session.addFollowup') }}</AppButton>
              </form>
            </div>
          </div>
        </div>
      </section>
    </main>

    <CallShell v-else :panels="surface.panels" @panel-change="panel => tutoring.setChatOpen(panel === 'chat')">
      <template #status="{ phone }">
        <CallStatusStrip :title="session?.title ?? ''" :elapsed="formattedDuration" :planned="session?.duration_minutes"
          :connection="connectionQuality" @back="goBack">
          <template #chips>
            <span v-if="speech.listening.value" class="capture-chip">{{ $t('interviews.session.transcriptState', { state: $t('interviews.session.on') }) }}</span>
            <span v-if="sentinel.isActive.value" class="capture-chip">{{ $t('interviews.session.sentinelState', { state: $t('interviews.session.on') }) }}</span>
          </template>
          <template #more>
            <button v-if="phone && surface.desktop.includes('captions') && !surface.phone.includes('captions')" class="more-item"
              :aria-pressed="speech.listening.value" :disabled="!canCaption" @click="toggleTranscription">{{ $t('tutoring.captions.button') }}</button>
            <button v-if="ownSeat" class="more-item" data-testid="call-own-choices" @click="openConsent(ownSeat, 'own')">{{ $t('interviews.consent.yourChoices') }}</button>
            <button class="more-item" data-testid="call-devices" @click="isIOS ? openAudioDevices() : openCallDevices()">{{ $t('tutoring.device.devices') }}</button>
            <button class="more-item" @click="openDebug">{{ $t('interviews.shell.connection') }}</button>
            <button class="more-item" @click="showSentinelDebug = true">{{ $t('interviews.session.sentinelDebugTitle') }}</button>
          </template>
        </CallStatusStrip>
      </template>
      <template #stage="{ phone }">
        <div class="flex min-h-0 flex-1 flex-col p-2">
          <div v-if="!tutoringActive" class="mb-3 flex flex-wrap items-center justify-between gap-3 rounded-lg border border-warning/40 bg-warning/10 p-3" data-testid="rejoin-call">
            <p class="text-sm text-foreground">{{ $t('interviews.session.callLost') }}</p>
            <AppButton class="min-h-11" size="sm" :loading="loading" @click="startInterview">{{ $t('interviews.session.rejoin') }}</AppButton>
          </div>
          <CallStage v-slot="{ tileStyle, primaryIndex }" :phone="phone" :count="peers.length + 1" :speaking="speakingTiles">
            <LiveParticipantTile
              v-for="(peer, index) in peers"
              :data-primary="index === primaryIndex"
              :speaking="peer.speaking === true"
              :muted="peer.mic_on === false"
              :key="peer.node_id"
              class="shrink-0"
              :style="tileStyle"
              :name="peer.display_name || peer.node_id.slice(0, 8)"
              :initials="participantInitials(peer.display_name || peer.node_id)"
              :video-src="tutoring.videoFrames.value[peer.node_id]"
              :connected="peer.connected"
              :label="$t('interviews.shell.remote')"
            />
            <LiveParticipantTile
              :name="interviewer?.display_name || $t('interviews.shell.interviewer')"
              :initials="participantInitials(interviewer?.display_name || $t('interviews.shell.interviewer'))"
              :video-src="tutoring.videoFrames.value.self"
              :muted="tutoring.sessionStatus.value?.audio_enabled === false"
              :data-primary="peers.length === primaryIndex"
              :speaking="selfSpeaking"
              self
              class="shrink-0"
              :style="tileStyle"
              :label="$t('interviews.shell.local')"
            >
              <template v-if="selfStream" #video>
                <video ref="selfVideo" autoplay muted playsinline class="absolute inset-0 h-full w-full scale-x-[-1] object-contain" />
              </template>
            </LiveParticipantTile>
          </CallStage>
        </div>
      </template>
      <template #controls="{ openPanel, phone }">
        <LiveSessionControls
          :compact="phone"
          :actions="phone ? surface.phone : surface.desktop"
          :captions-on="speech.listening.value"
          :can-caption="canCaption"
          :unread-chat="tutoring.unreadChatCount.value"
          @captions="toggleTranscription"
          @panel="openPanel"
          :audio-enabled="tutoring.sessionStatus.value?.audio_enabled ?? false"
          :video-enabled="tutoring.sessionStatus.value?.video_enabled ?? false"
          :screen-sharing="tutoring.sessionStatus.value?.screen_sharing ?? false"
          :mic-level="tutoring.micLevel.value"
          :incoming-level="tutoring.outputLevel.value"
          :can-share-screen="!isMobilePlatform"
          :busy="tutoring.mediaBusy.value"
          :end-label="$t('interviews.shell.end')"
          @toggle-audio="tutoring.toggleAudio(!(tutoring.sessionStatus.value?.audio_enabled ?? false))"
          @toggle-video="tutoring.toggleVideo(!(tutoring.sessionStatus.value?.video_enabled ?? false))"
          @toggle-screen-share="tutoring.toggleScreenShare(!(tutoring.sessionStatus.value?.screen_sharing ?? false))"
          @end="confirmEnd = true"
        />
      </template>
      <template #transcript>
        <section class="flex h-full min-h-0 flex-col overflow-y-auto">
          <div class="shrink-0 border-b border-border p-3">
            <div class="flex items-center justify-between gap-2">
              <div class="min-w-0">
                <h2 class="text-sm font-semibold text-foreground">{{ $t('interviews.session.liveTranscript') }}</h2>
                <p class="text-xs text-muted-foreground">{{ $t('interviews.session.attributedLocal') }}</p>
                <p v-if="unassignedRemoteCount" class="mt-1 text-xs text-warning-text">{{ $t('interviews.session.unassignedRemote', { count: unassignedRemoteCount }) }}</p>
              </div>
              <button
                class="shrink-0 rounded-full px-2.5 py-1 text-xs font-medium"
                :class="speech.listening.value ? 'bg-destructive/10 text-destructive' : speech.locallyAvailable.value ? 'bg-success/10 text-success-text' : 'bg-muted text-muted-foreground'"
                :disabled="!canCaption"
                @click="toggleTranscription"
              >
                {{ speech.listening.value ? $t('interviews.session.stopListening') : speech.locallyAvailable.value ? $t('interviews.session.startStt') : $t('interviews.session.sttUnavailable') }}
              </button>
            </div>
            <label for="call-speaker" class="mt-3 block text-xs font-medium text-muted-foreground">{{ $t('interviews.session.speakerLabel') }}</label>
            <select id="call-speaker" v-model="selectedSpeakerId" class="input mt-1 py-1.5 text-xs">
              <option v-for="participant in participants" :key="participant.id" :value="participant.id">{{ participant.display_name }} · {{ $t('interviews.shell.role.' + participant.role) }}</option>
            </select>
            <p v-if="speech.error.value" class="mt-2 text-xs text-warning-text">{{ speech.error.value }} {{ $t('interviews.session.manualFallback') }}</p>
          </div>

          <div class="min-h-0 flex-1 space-y-3 overflow-y-auto p-3" data-testid="call-transcript">
            <div v-if="transcript.length === 0" class="rounded-xl border border-dashed border-border p-5 text-center">
              <p class="text-sm font-medium text-foreground">{{ $t('interviews.session.emptyTranscript') }}</p>
              <p class="mt-1 text-xs leading-relaxed text-muted-foreground">{{ $t('interviews.session.emptyTranscriptHint') }}</p>
            </div>
            <article v-for="segment in transcript" :key="segment.id" class="rounded-xl border border-border bg-background p-3">
              <div class="flex items-center justify-between gap-2">
                <p class="truncate text-xs font-semibold text-primary">{{ segment.speaker_label }}</p>
                <span class="font-mono text-xs text-muted-foreground">{{ formatTime(segment.start_ms) }}</span>
              </div>
              <p class="mt-1.5 text-sm leading-relaxed text-foreground">{{ segment.text }}</p>
              <p class="mt-2 text-xs uppercase tracking-wide text-muted-foreground">{{ $t('interviews.shell.source.' + segment.source) }}</p>
            </article>
            <div v-if="speech.interimText.value" class="rounded-xl border border-primary/20 bg-primary/5 p-3 text-sm italic text-muted-foreground">{{ speech.interimText.value }}</div>
          </div>

          <form class="shrink-0 border-t border-border p-3" @submit.prevent="submitManualTranscript">
            <textarea v-model="manualTranscript" rows="2" class="input resize-none text-sm" :placeholder="$t('interviews.session.manualPlaceholder')" />
            <div class="mt-2 flex items-center justify-between gap-2">
              <span class="text-xs text-muted-foreground">{{ $t('interviews.session.requiresConsent', { name: selectedSpeaker?.display_name || $t('interviews.session.speaker') }) }}</span>
              <AppButton type="submit" size="xs" :disabled="!manualTranscript.trim() || !selectedSpeaker?.consent_transcription">{{ $t('interviews.common.add') }}</AppButton>
            </div>
          </form>
        </section>

      </template>
      <template #peek="{ openPanel }">
        <button class="peek-arrow" :aria-label="$t('learn.player.previous')" :disabled="peekIndex === 0" @click="moveCriterion(-1)">
          <svg aria-hidden="true" class="size-5 rtl:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
          </svg>
        </button>
        <button class="min-w-0 flex-1 truncate rounded-lg px-2 text-start text-sm font-semibold hover:bg-muted" @click="openPanel('guide')">
          {{ peekCriterion?.label ?? $t('interviews.shell.panel.guide') }}
        </button>
        <button class="peek-arrow" :aria-label="$t('common.actions.next')" :disabled="peekIndex + 1 >= criteria.length" @click="moveCriterion(1)">
          <svg aria-hidden="true" class="size-5 rtl:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
          </svg>
        </button>
      </template>
      <template #guide>
        <div ref="guideList" class="space-y-4 p-3">
          <section v-for="group in guideGroups" :key="group.criterion?.id ?? 'other'" class="space-y-2">
            <template v-if="group.criterion">
              <button class="flex min-h-11 w-full items-center justify-between gap-2 rounded-lg border border-border px-3 text-start text-sm"
                :aria-current="group.criterion.id === peekCriterion?.id || undefined"
                @click="cycleCriterion(group.criterion.id, group.criterion.status)">
                <strong>{{ group.criterion.label }}</strong>
                <span class="text-xs">{{ $t('interviews.shell.coverage.' + group.criterion.status) }}</span>
              </button>
              <ul class="space-y-2 text-sm">
                <li v-for="question in group.criterion.follow_ups.filter(q => !group.suggestions.some(s => s.question === q))" :key="question">
                  {{ question }}
                </li>
              </ul>
            </template>
            <h2 v-else class="text-sm font-semibold">{{ $t('interviews.shell.general') }}</h2>
            <article v-for="suggestion in group.suggestions" :key="suggestion.id" class="rounded-xl border border-primary/20 bg-primary/[0.035] p-3">
              <p class="text-sm font-medium leading-snug text-foreground">{{ suggestion.question }}</p>
              <p class="mt-1 text-xs leading-relaxed text-muted-foreground">{{ suggestion.reason }}</p>
              <div class="mt-3 flex flex-wrap gap-2">
                <AppButton size="xs" @click="askFollowup(suggestion)">{{ $t('interviews.session.askNow') }}</AppButton>
                <AppButton size="xs" variant="outline" @click="setFollowupStatus(suggestion.id, 'asked')">{{ $t('interviews.session.markAsked') }}</AppButton>
                <AppButton size="xs" variant="ghost" @click="setFollowupStatus(suggestion.id, 'dismissed')">{{ $t('interviews.session.dismiss') }}</AppButton>
              </div>
            </article>
          </section>
        </div>
      </template>
      <template #notes>
        <form class="mt-auto shrink-0 border-t border-border p-3" @submit.prevent="savePrivateNote">
          <AppTextarea v-model="privateNote" :rows="5" :label="$t('interviews.session.privateNotes')" :placeholder="$t('interviews.session.notesPlaceholder')" />
          <AppButton class="mt-2" type="submit" variant="outline" :disabled="!privateNote.trim()">{{ $t('interviews.session.saveNote') }}</AppButton>
        </form>
      </template>
      <template #chat>
        <h2 class="shrink-0 border-b border-border p-3 text-sm font-semibold">{{ $t('interviews.shell.chatAudience') }}</h2>
        <div class="min-h-0 flex-1 space-y-2 overflow-y-auto p-3">
          <p v-if="tutoring.chatMessages.value.length === 0" class="py-8 text-center text-sm text-muted-foreground">{{ $t('interviews.session.chatEmpty') }}</p>
          <TransitionGroup name="motion-rise">
            <div v-for="(message, index) in tutoring.chatMessages.value" :key="index" data-call-message class="rounded-lg bg-muted p-3">
              <p class="text-xs font-semibold text-primary-text">{{ message.sender_name || (message.sender === 'self' ? $t('interviews.live.you') : message.sender.slice(0, 8)) }}</p>
              <p class="mt-1 text-sm text-foreground">{{ message.text }}</p>
            </div>
          </TransitionGroup>
        </div>
        <form class="flex shrink-0 gap-2 border-t border-border p-3" @submit.prevent="sendChat"><input v-model="chatInput" class="input min-w-0 flex-1" :placeholder="$t('interviews.session.chatPlaceholder')" /><AppButton type="submit" size="sm" :disabled="!chatInput.trim()">{{ $t('interviews.common.send') }}</AppButton></form>
      </template>
      <template #people>
        <InterviewConsentRows class="px-3" :participants="participants" :panel-seat="isPanelSeat" :sentinel-enabled="!!session?.sentinel_enabled"
          :own-id="ownSeat?.id ?? null" @own="person => openConsent(person, 'own')" @hand-over="person => openConsent(person, 'handOver')" />
      </template>
      <template #signals>
        <InterviewSignalFeed class="p-3" :entries="signalEntries" live :live-marked-at="liveMarkedAt" @mark="markQuestion" @live="markLiveSegment" />
      </template>
    </CallShell>

    <ConfirmDialog :open="confirmEnd" :title="$t('interviews.shell.confirmEnd')" :message="$t('interviews.shell.confirmMessage')"
      :confirm-label="$t('interviews.shell.end')" confirm-variant="danger" @cancel="confirmEnd = false" @confirm="confirmEnd = false; endInterview()" />
    <AppModal :open="showConsent" :title="consentMode === 'own' ? $t('interviews.consent.yourChoices') : $t('interviews.consent.handOverTitle', { name: consentParticipant?.display_name ?? '' })" max-width="34rem" @close="showConsent = false">
      <p class="text-sm leading-relaxed text-muted-foreground">{{ consentMode === 'own' ? $t('interviews.consent.ownIntro') : $t('interviews.consent.handOverIntro', { name: consentParticipant?.display_name ?? '' }) }}</p>
      <div class="mt-5 space-y-3">
        <label class="consent-row"><input v-model="consentDraft.consent_transcription" type="checkbox" class="accent-primary" /><span><strong>{{ $t('interviews.session.attributedTranscript') }}</strong><small>{{ $t('interviews.session.attributedTranscriptHelp') }}</small></span></label>
        <label v-if="session?.record_audio" class="consent-row"><input v-model="consentDraft.consent_audio_recording" type="checkbox" class="accent-primary" /><span><strong>{{ $t('interviews.session.audioRecording') }}</strong><small>{{ $t('interviews.session.recordingHelp') }}</small></span></label>
        <label v-if="session?.record_video" class="consent-row"><input v-model="consentDraft.consent_video_recording" type="checkbox" class="accent-primary" /><span><strong>{{ $t('interviews.session.videoRecording') }}</strong><small>{{ $t('interviews.session.recordingHelp') }}</small></span></label>
        <label v-if="session?.sentinel_enabled" class="consent-row"><input v-model="consentDraft.consent_sentinel" type="checkbox" class="accent-primary" /><span><strong>{{ $t('interviews.session.sentinelSignals') }}</strong><small>{{ $t('interviews.session.sentinelHelp') }}</small></span></label>
        <label v-if="session?.sentinel_enabled" class="consent-row"><input v-model="consentDraft.consent_camera" type="checkbox" class="accent-primary" /><span><strong>{{ $t('interviews.session.cameraSentinel') }}</strong><small>{{ $t('interviews.session.cameraSentinelHelp') }}</small></span></label>
      </div>
      <template #footer><div class="flex justify-end gap-2"><AppButton class="min-h-11" variant="outline" @click="showConsent = false">{{ $t('interviews.common.cancel') }}</AppButton><AppButton class="min-h-11" data-testid="consent-save" @click="saveConsent">{{ $t('interviews.session.recordChoices') }}</AppButton></div></template>
    </AppModal>

    <AppModal :open="showAudioDevices" :title="$t('interviews.session.audioTitle')" max-width="30rem" @close="showAudioDevices = false">
      <div class="space-y-4">
        <label class="block"><span class="label text-xs text-muted-foreground">{{ $t('interviews.session.microphone') }}</span><select v-model="selectedMic" class="input"><option v-for="device in availableDevices?.audio_inputs ?? []" :key="device.id" :value="device.id">{{ device.name || device.id }}{{ device.is_default ? $t('interviews.session.defaultDevice') : '' }}</option></select></label>
        <label class="block"><span class="label text-xs text-muted-foreground">{{ $t('interviews.session.speakerOutput') }}</span><select v-model="selectedOutput" class="input"><option v-for="device in availableDevices?.audio_outputs ?? []" :key="device.id" :value="device.id">{{ device.name || device.id }}{{ device.is_default ? $t('interviews.session.defaultDevice') : '' }}</option></select></label>
        <p class="text-xs leading-relaxed text-muted-foreground">{{ $t('interviews.session.deviceHelp') }}</p>
      </div>
      <template #footer><div class="flex justify-end gap-2"><AppButton class="min-h-11" variant="outline" @click="showAudioDevices = false">{{ $t('interviews.common.cancel') }}</AppButton><AppButton class="min-h-11" @click="applyAudioDevices">{{ $t('interviews.common.apply') }}</AppButton></div></template>
    </AppModal>

    <AppModal :open="showCallDevices" :title="$t('tutoring.device.devices')" max-width="30rem" @close="showCallDevices = false">
      <CallDevicePicker
        in-call
        :model-value="deviceChoice"
        :devices="callDevices.devices.value"
        :disabled="tutoring.mediaBusy.value"
        @update:model-value="value => Object.assign(deviceChoice, value)"
        @camera-change="camera => tutoring.setCamera(camera).catch(() => undefined)"
      />
    </AppModal>



    <LiveDiagnosticsModal :open="showDiagnostics" :diagnostics="diagnostics" @close="showDiagnostics = false" @refresh="openDebug" />

    <AppModal :open="showSentinelDebug" :title="$t('interviews.session.sentinelDebugTitle')" max-width="48rem" @close="showSentinelDebug = false">
      <p class="text-sm leading-relaxed text-muted-foreground">{{ $t('interviews.session.sentinelDebugHelp') }}</p>
      <div class="mt-4 grid gap-3 sm:grid-cols-3">
        <div class="rounded-lg bg-muted p-3"><p class="text-xs uppercase text-muted-foreground">{{ $t('interviews.session.integrity') }}</p><p class="mt-1 font-mono text-lg text-foreground">{{ Math.round(sentinel.integrityScore.value * 100) }}%</p></div>
        <div class="rounded-lg bg-muted p-3"><p class="text-xs uppercase text-muted-foreground">{{ $t('interviews.session.consistency') }}</p><p class="mt-1 font-mono text-lg text-foreground">{{ Math.round(sentinel.consistencyScore.value * 100) }}%</p></div>
        <div class="rounded-lg bg-muted p-3"><p class="text-xs uppercase text-muted-foreground">{{ $t('interviews.session.cameraSignals') }}</p><p class="mt-1 text-sm text-foreground">{{ sentinel.cameraOptedIn.value ? $t('interviews.session.consented') : $t('interviews.session.off') }}</p></div>
      </div>
      <pre class="mt-4 max-h-[48vh] overflow-auto rounded-lg bg-muted p-3 font-mono text-xs text-foreground whitespace-pre-wrap break-all select-all">{{ JSON.stringify(sentinel.debug, null, 2) }}</pre>
    </AppModal>

    <SentinelLiveIndicator />
  </div>
  <div v-else-if="initialLoad" role="status" class="mx-auto grid w-full max-w-[1200px] gap-5 p-6 md:grid-cols-2">
    <span class="sr-only">{{ $t('interviews.common.loading') }}</span>
    <div class="aspect-video rounded-xl bg-muted" /><div class="h-20 rounded-xl bg-muted" />
  </div>
  <div v-else class="grid min-h-80 place-content-center gap-4 text-center">
    <p role="status">{{ error || $t('interviews.common.notFound') }}</p>
    <AppButton variant="outline" class="min-h-11" @click="goBack">{{ $t('common.actions.back') }}</AppButton>
  </div>
</template>

<style scoped>
.peek-arrow { display: grid; place-items: center; flex-shrink: 0; border-radius: var(--radius-lg); color: var(--app-foreground); }
.peek-arrow:not(:disabled):hover { background: var(--app-muted); }
.peek-arrow:disabled { opacity: .35; }
.more-item { min-height: 44px; padding-inline: .75rem; text-align: start; }
.more-item:hover, .more-item:focus-visible { background: var(--app-muted); }
.capture-chip { border-radius: var(--radius-lg); background: var(--app-muted); padding: .25rem .5rem; font-size: .75rem; }

.consent-row {
  display: flex;
  align-items: flex-start;
  gap: 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: var(--radius);
  padding: 0.8rem;
  cursor: pointer;
}

.consent-row input {
  margin-top: 0.2rem;
}

.consent-row span {
  display: grid;
  gap: 0.2rem;
}

.consent-row strong {
  color: var(--app-foreground);
  font-size: 0.875rem;
  font-weight: 600;
}

.consent-row small {
  color: var(--app-muted-foreground);
  font-size: 0.75rem;
  line-height: 1.45;
}
</style>
