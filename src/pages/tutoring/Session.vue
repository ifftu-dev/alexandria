<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute, useRouter } from 'vue-router'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useInterviewCheck } from '@/composables/useInterviewCheck'
import { useCandidateChoices } from '@/composables/useCandidateChoices'
import { useSentinel } from '@/composables/useSentinel'
import { useLocalSpeechRecognition } from '@/composables/useLocalSpeechRecognition'
import { usePlatform } from '@/composables/usePlatform'
import { LiveDiagnosticsModal, LiveParticipantTile, LiveSessionControls } from '@/components/live'
import { useAndroidBack } from '@/composables/useAndroidBack'
import CallShell from '@/components/live/shell/CallShell.vue'
import CallStage from '@/components/live/shell/CallStage.vue'
import CallStatusStrip from '@/components/live/shell/CallStatusStrip.vue'
import SharedIntegrityReport from '@/components/integrity/SharedIntegrityReport.vue'
import QrCodeDisplay from '@/components/tutoring/QrCodeDisplay.vue'
import { AppAlert, AppButton, AppModal } from '@/components/ui'
import { useProfiles } from '@/composables/useProfiles'
import type { SentIntegrityReport } from '@/composables/useInterviewCheck'
import type { DeviceList, HiringRecord, InterviewConsentChoices } from '@/types'
import type { SentinelFrame } from '@/utils/sentinel/frame'
import { openCameraPreview } from '@/utils/callCamera'
import { errorMessage } from '@/utils/errorMessage'
import { callHome, callSurface, callWording, sharesInvites } from '@/utils/callKinds'
import { useCallDevices } from '@/composables/useCallDevices'
import CallDevicePicker from '@/components/live/CallDevicePicker.vue'
import InterviewAgenda from '@/components/interviews/InterviewAgenda.vue'
import { clearTranscriptChoice } from '@/utils/transcriptChoice'
import { useInterviewBooking } from '@/composables/useInterviewBooking'
import type { CallPanel } from '@/utils/callKinds'
import type { InterviewAgenda as Agenda, InterviewRoundLink } from '@/types'
import { vFormulaText } from '@/utils/formulas'

const { t } = useI18n()
const { invoke } = useLocalApi()
const profiles = useProfiles()
const route = useRoute()
const router = useRouter()
const {
  sessionStatus,
  sessions,
  refreshSessions,
  joinRoom,
  lastError,
  videoFrames,
  chatMessages,
  transcriptMessages,
  peerNames,
  unreadChatCount,
  micLevel,
  outputLevel,
  refreshStatus,
  leaveRoom,
  toggleVideo,
  toggleAudio,
  toggleScreenShare,
  sendChat,
  sendTranscript,
  startPolling,
  stopPolling,
  setupEventListeners,
  setChatOpen,
  listDevices,
  setAudioDevices,
  getDiagnostics,
  setCamera,
  mediaBusy,
} = useTutoringRoom()
const callDevices = useCallDevices()
const deviceChoice = callDevices.choice
const showCallDevices = ref(false)

const { isMobilePlatform, isIOS } = usePlatform()
const speech = useLocalSpeechRecognition()
// The candidate's integrity check, when they chose to run it for an
// interview held in Alexandria. It ends, and its result is sent, when they
// leave the call.
const interviewCheck = useInterviewCheck()
const sentinel = useSentinel()
const checkRunning = computed(() => interviewCheck.running.value !== null)
// The candidate's own choices, sent to the panel from the lobby. They change
// or withdraw them here; each change is sent the same way, and a withdrawn
// check stops capturing on this device at once.
const candidateChoices = useCandidateChoices()
const choiceDraft = ref<InterviewConsentChoices>({ transcript: false, integrity: false, camera: false, voice: false })
const savingChoices = ref(false)
const choicesError = ref<string | null>(null)

const sessionId = computed(() => route.params.id as string)
const ticketCopied = ref(false)
let previewGeneration = 0
const blockFailed = ref(false)
const showLeaveConfirm = ref(false)
const showChecks = ref(false)
const showDiagnostics = ref(false)
const diagnosticsData = ref<Record<string, unknown> | null>(null)
const chatInput = ref('')
const chatScrollRef = ref<HTMLElement | null>(null)
const showTicketFallback = ref(false)
const showQrInvite = ref(false)
const dismissedError = ref(false)
const showAudioDevices = ref(false)
const showCaptionConsent = ref(false)
const sharedCaptionsEnabled = ref(false)
const loadingAudioDevices = ref(false)
const applyingAudioDevices = ref(false)
const availableDevices = ref<DeviceList | null>(null)
const selectedMicInput = ref<string | null>(null)
const selectedAudioOutput = ref<string | null>(null)

// Duration timer
const elapsedSeconds = ref(0)
let durationInterval: ReturnType<typeof setInterval> | null = null

onMounted(async () => {
  await setupEventListeners()
  await Promise.all([refreshStatus(), refreshSessions()])
  startPolling(2000)
  // Update elapsed time every second
  durationInterval = setInterval(() => {
    if (sessionStatus.value?.started_at) {
      elapsedSeconds.value = Math.floor((Date.now() - sessionStatus.value.started_at) / 1000)
    }
  }, 1000)
})

onUnmounted(() => {
  stopPolling()
  setChatOpen(false)
  stopCheckCamera()
  stopSelfPreview()
  speech.stop()
  if (durationInterval) {
    clearInterval(durationInterval)
    durationInterval = null
  }
})

// Reset dismissed error when a new error occurs
watch(() => lastError.value, () => {
  dismissedError.value = false
})

const isActive = computed(() => sessionStatus.value?.session_id === sessionId.value)
function requestLeave() {
  if (sessionStatus.value?.requires_guardian) void handleLeave()
  else showLeaveConfirm.value = true
}
useAndroidBack(() => isActive.value, requestLeave)
const sessionRecord = computed(() => sessions.value.find(s => s.id === sessionId.value))
// What this call is for. An interview or classroom call shows on this
// screen too, but offers no invite and leads back to its own home.
const callKind = computed(() => sessionRecord.value?.kind ?? (route.name === 'interview-call' ? 'interview_candidate' : 'tutoring'))
const offersInvites = computed(() => sharesInvites(callKind.value))
const isInterviewCall = computed(() => callKind.value.startsWith('interview_'))
const homeRoute = computed(() => callHome(
  sessionRecord.value ?? { id: sessionId.value, kind: callKind.value },
  typeof route.query.cloud === 'string' ? route.query.cloud : null,
))
const sessionEnded = computed(() => sessionRecord.value?.status === 'ended')
const sessionTitle = computed(() => (isActive.value ? sessionStatus.value?.session_title : sessionRecord.value?.title) || t(callWording(callKind.value).title))
/** The candidate's side of an interview, as opposed to open tutoring. */
const isCandidate = computed(() => callKind.value === 'interview_candidate')
// The panels and controls this seat gets. Any interview shown here is a
// guest's seat; the panel's own seats have their own screen.
const surface = computed(() => {
  const rule = callSurface(isInterviewCall.value ? 'interview_candidate' : 'tutoring', interviewCheck.voiceChecks.value)
  return offersInvites.value ? rule : { ...rule, panels: rule.panels.filter(panel => panel !== 'invite') }
})
// The candidate's accepted invitation names the role and the organisation.
const invitation = ref<HiringRecord | null>(null)
const interviewId = computed(() => (isCandidate.value ? sessionRecord.value?.context_id : null) ?? null)
watch(interviewId, async (id) => {
  if (!id) return
  try {
    const history = await invoke<HiringRecord[]>('hiring_history')
    invitation.value = history.find(record => record.kind === 'interview' && record.id === id) ?? null
  } catch {
    invitation.value = null
  }
}, { immediate: true })
// The candidate's agenda for this call, from the application round that
// holds it: named by the waiting room, or looked up by the interview. Read
// again each time the Agenda tab opens, so a reordered agenda shows.
const booking = useInterviewBooking()
const roundLink = ref<InterviewRoundLink | null>(null)
const agenda = ref<Agenda | null>(null)
const agendaLoading = ref(false)
const agendaFailed = ref(false)
async function loadAgenda() {
  if (!roundLink.value) {
    const application = route.query.application
    const round = route.query.round
    const cloud = route.query.cloud
    if (typeof application === 'string' && typeof round === 'string') roundLink.value = { application_id: application, round_id: round }
    else if (interviewId.value && typeof cloud === 'string') roundLink.value = await booking.roundFor(cloud, interviewId.value).catch(() => null)
  }
  if (!roundLink.value) return
  agendaLoading.value = true
  agendaFailed.value = false
  try { agenda.value = await booking.agenda(roundLink.value.application_id, roundLink.value.round_id) }
  catch { agendaFailed.value = true }
  finally { agendaLoading.value = false }
}
function onPanel(panel: CallPanel | null) {
  setChatOpen(panel === 'chat')
  if (panel === 'agenda' && isCandidate.value) void loadAgenda()
}
const stripTitle = computed(() => invitation.value
  ? t('interviews.call.stripTitle', { role: invitation.value.role_label, organisation: invitation.value.organization })
  : sessionTitle.value)
const selfName = computed(() => profiles.displayName.value || t('interviews.call.you'))
const joining = ref(false)
async function rejoin() {
  // Only open tutoring rejoins from here; other kinds rejoin from their own
  // screen, which runs their consent and checks first.
  if (!sessionRecord.value?.ticket || sessionEnded.value || callKind.value !== 'tutoring') return
  joining.value = true
  try { const joined = await joinRoom(sessionRecord.value.ticket, sessionRecord.value.title); await router.replace(`/tutoring/${joined.id}`) } catch { /* useTutoringRoom exposes the error in lastError. */ } finally { joining.value = false }
}
const peers = computed(() => sessionStatus.value?.peers ?? [])
const videoEnabled = computed(() => sessionStatus.value?.video_enabled ?? false)
const audioEnabled = computed(() => sessionStatus.value?.audio_enabled ?? false)
const selfSpeaking = computed(() => sessionStatus.value?.self_speaking === true)
const speakingTiles = computed(() => [...peers.value.map(peer => peer.speaking), selfSpeaking.value])
const screenSharing = computed(() => sessionStatus.value?.screen_sharing ?? false)
const latestCaption = computed(() => transcriptMessages.value[transcriptMessages.value.length - 1] ?? null)
// Fallback for screen-share preview, which still flows through the Rust JPEG
// bridge. Camera self-preview is rendered via a native MediaStream below to
// avoid the Rust→JS JPEG-over-IPC bottleneck that produced choppy, low-res
// playback at 720p.
const selfVideoSrc = computed(() => videoFrames.value['self'] ?? null)

// ── Native self-preview (camera) via getUserMedia ─────────────────
// Renders the local camera in a <video> element with no IPC round-trip.
// The Rust side still captures independently for publish-to-peers.
const selfVideoEl = ref<HTMLVideoElement | null>(null)
const selfStream = ref<MediaStream | null>(null)
const selfStreamActive = computed(() => selfStream.value !== null && !screenSharing.value)

async function attachSelfStream() {
  const stream = selfStream.value
  if (!stream) return
  await nextTick()
  const el = selfVideoEl.value
  if (el && el.srcObject !== stream) {
    el.srcObject = stream
    el.play().catch(() => { /* autoplay policy — muted should avoid this */ })
  }
}

async function startSelfPreview() {
  // On iOS the call itself holds the camera and hands the webview JPEG frames
  // (selfVideoSrc); opening it here would get a blank stream. Elsewhere the
  // webview opens the same camera the call publishes, by the name the call
  // reports, so the self view shows what everyone else sees. No name (the
  // camera did not open, or Android's Camera2 source) leaves the JPEG frames.
  if (isIOS) return
  if (selfStream.value) return
  const cameraName = cameraNameNow.value
  try {
    const generation = previewGeneration
    const stream = await openCameraPreview(cameraName)
    if (!stream) return
    if (generation !== previewGeneration || selfStream.value || cameraNameNow.value !== cameraName) {
      for (const track of stream.getTracks()) track.stop()
      return
    }
    selfStream.value = stream
    if (checkRunning.value) sentinel.reportCameraDevice(stream.getVideoTracks?.()[0]?.label ?? null)
    await attachSelfStream()
  } catch (e) {
    console.warn('[tutoring] self-preview camera failed to open:', e)
  }
}

function stopSelfPreview() {
  previewGeneration++
  const stream = selfStream.value
  if (!stream) return
  for (const track of stream.getTracks()) track.stop()
  selfStream.value = null
  if (selfVideoEl.value) selfVideoEl.value.srcObject = null
}

// Sync with session video state. Only run the native preview when the
// camera track is on AND we're not screen-sharing (screen share reuses the
// Rust JPEG bridge).
// The camera the self view should show: the published one, while the
// camera is on and the screen is not being shared.
const cameraNameNow = computed(() =>
  isActive.value && videoEnabled.value && !screenSharing.value ? (sessionStatus.value?.camera_name ?? null) : null,
)
watch(
  cameraNameNow,
  (camera) => {
    stopSelfPreview()
    if (camera) void startSelfPreview()
  },
  { immediate: true },
)

// With the camera allowed for the integrity check, Sentinel looks at the same
// self-preview the candidate sees: face presence every 3s, gaze every 1.5s.
// Frames are scored in memory; nothing is kept or sent.
//
// On iOS that preview is not a webview stream — the call holds the camera
// and hands the webview JPEG frames — so the check decodes the latest one.
const nativeSelfFrames = computed(() => !selfStreamActive.value && videoEnabled.value && !screenSharing.value && selfVideoSrc.value !== null)
const checkCameraLive = computed(() => selfStreamActive.value || nativeSelfFrames.value)
let checkFaceTimer: ReturnType<typeof setInterval> | null = null
let checkGazeTimer: ReturnType<typeof setInterval> | null = null
let faceInFlight = false
let gazeInFlight = false
async function checkFrame(): Promise<SentinelFrame | null> {
  if (selfStreamActive.value) return selfVideoEl.value
  const src = nativeSelfFrames.value ? selfVideoSrc.value : null
  if (!src) return null
  const still = new Image()
  still.src = src
  try {
    await still.decode()
  } catch {
    return null
  }
  return still
}
function startCheckCamera() {
  if (checkFaceTimer || checkGazeTimer) return
  checkFaceTimer = setInterval(() => {
    if (faceInFlight) return
    faceInFlight = true
    void checkFrame()
      .then((frame) => { if (frame && checkFaceTimer) sentinel.verifyFace(frame) })
      .finally(() => { faceInFlight = false })
  }, 3000)
  checkGazeTimer = setInterval(() => {
    if (gazeInFlight) return
    gazeInFlight = true
    void checkFrame()
      .then((frame) => (frame && checkGazeTimer ? sentinel.scoreGaze(frame) : null))
      .finally(() => { gazeInFlight = false })
  }, 1500)
}
function stopCheckCamera() {
  if (checkFaceTimer) clearInterval(checkFaceTimer)
  if (checkGazeTimer) clearInterval(checkGazeTimer)
  checkFaceTimer = null
  checkGazeTimer = null
  faceInFlight = false
  gazeInFlight = false
}
watch(
  [checkRunning, () => sentinel.cameraOptedIn.value, checkCameraLive],
  ([running, camera, live]) => {
    if (running && camera && live) startCheckCamera()
    else stopCheckCamera()
  },
  { immediate: true },
)

/**
 * Leaving ends the check and sends its result. The candidate stays on the
 * closing card, which shows what was sent; anyone else goes back to the
 * interview's waiting room.
 */
async function finishCheck(): Promise<boolean> {
  if (!checkRunning.value) return false
  stopCheckCamera()
  const next = await interviewCheck.finish()
  if (isCandidate.value) await loadShared()
  else if (next) await router.push(next)
  return next !== null
}

// The panel can end the room too; the check ends with it, and so does the
// candidate's transcript choice for this interview.
watch(sessionEnded, (ended) => {
  if (!ended) return
  if (interviewId.value) clearTranscriptChoice(interviewId.value)
  void finishCheck()
})

// The candidate's interview is over once they leave or the panel ends it.
const left = ref(route.query.left === '1' && !isActive.value)
const closing = computed(() => isCandidate.value && (left.value || sessionEnded.value))
const shared = ref<SentIntegrityReport[]>([])
const unsentHere = computed(() => !!interviewId.value && interviewCheck.unsent.value?.interviewId === interviewId.value)
const retrying = ref(false)
async function loadShared() {
  const id = interviewId.value
  if (!id) return
  try {
    shared.value = await interviewCheck.sent(id)
  } catch {
    shared.value = []
  }
}
watch(closing, (closed) => {
  if (closed) void loadShared()
}, { immediate: true })
async function retrySend() {
  retrying.value = true
  try {
    if (await interviewCheck.send()) await loadShared()
  } finally {
    retrying.value = false
  }
}

// Re-attach when the self view's element appears.
watch(selfVideoEl, () => {
  if (selfStream.value) attachSelfStream()
})

/** Connection quality: 'good' | 'fair' | 'poor' | 'none' based on peer connectivity. */
const connectionQuality = computed(() => {
  if (!isActive.value) return 'none'
  const total = peers.value.length
  if (total === 0) return 'good' // no peers yet, but we're connected
  const connected = peers.value.filter(p => p.connected).length
  const ratio = connected / total
  if (ratio >= 1) return 'good'
  if (ratio >= 0.5) return 'fair'
  return 'poor'
})

/** The connection in the status strip's words. */
const connectionWord = computed(() => ({ good: 'good', fair: 'unstable', poor: 'reconnecting', none: 'reconnecting' } as const)[connectionQuality.value])

const formattedDuration = computed(() => {
  const s = elapsedSeconds.value
  const hours = Math.floor(s / 3600)
  const mins = Math.floor((s % 3600) / 60)
  const secs = s % 60
  if (hours > 0) {
    return `${hours}:${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`
  }
  return `${mins}:${String(secs).padStart(2, '0')}`
})

// Auto-scroll chat
watch(chatMessages, () => {
  nextTick(() => {
    if (chatScrollRef.value) {
      chatScrollRef.value.scrollTop = chatScrollRef.value.scrollHeight
    }
  })
})

async function copyTicket() {
  if (!sessionStatus.value?.ticket) return
  try {
    await navigator.clipboard.writeText(sessionStatus.value.ticket)
    ticketCopied.value = true
    setTimeout(() => { ticketCopied.value = false }, 2000)
  } catch {
    // Clipboard API failed (e.g., insecure context) — show fallback
    showTicketFallback.value = true
  }
}

function stopLocalCapture() {
  stopSelfPreview()
  stopCheckCamera()
  speech.stop()
}
async function guardCallNavigation() {
  if (!isActive.value) return true
  if (sessionStatus.value?.requires_guardian) {
    stopLocalCapture()
    await leaveRoom()
    return !isActive.value
  }
  if (!isIOS) return true
  requestLeave()
  return false
}
onBeforeRouteLeave(guardCallNavigation)
onBeforeRouteUpdate((to, from) => to.params.id === from.params.id || guardCallNavigation())
function openChoices() {
  const current = candidateChoices.choices.value
  choiceDraft.value = {
    transcript: current?.transcript ?? false,
    integrity: checkRunning.value,
    camera: checkRunning.value && sentinel.cameraOptedIn.value,
    voice: checkRunning.value && interviewCheck.voiceChecks.value,
  }
  choicesError.value = null
  showChecks.value = true
}

async function applyChoices(next: InterviewConsentChoices) {
  savingChoices.value = true
  choicesError.value = null
  try {
    // Stop what was withdrawn before telling the panel.
    if (!next.integrity && checkRunning.value) await interviewCheck.abandon()
    if (!next.camera && sentinel.cameraOptedIn.value) sentinel.setCameraOptedIn(false)
    if (!next.voice && interviewCheck.voiceChecks.value) await interviewCheck.stopVoiceChecks()
    await candidateChoices.announce(next)
    showChecks.value = false
  } catch (cause) {
    choicesError.value = errorMessage(cause)
  } finally {
    savingChoices.value = false
  }
}

function saveChoices() {
  const running = checkRunning.value
  void applyChoices({
    transcript: choiceDraft.value.transcript,
    integrity: running,
    camera: running && choiceDraft.value.camera,
    voice: running && choiceDraft.value.voice,
  })
}

/** Withdraw the integrity check: it stops now and nothing from it is sent. */
function withdrawChecks() {
  void applyChoices({ transcript: choiceDraft.value.transcript, integrity: false, camera: false, voice: false })
}

async function handleLeave(block = false) {
  const ticket = sessionStatus.value?.invitation
  stopLocalCapture()
  showLeaveConfirm.value = false
  try {
    // The panel ending the room can finish the check first.
    const hadCheck = checkRunning.value
    const leaving = leaveRoom()
    if (block && ticket) {
      try { await invoke('safety_block_invitation', { ticket }) }
      catch { blockFailed.value = true }
    }
    await leaving
    if (blockFailed.value) return
    candidateChoices.clear()
    if (isCandidate.value) {
      left.value = true
      await finishCheck()
      return
    }
    if (await finishCheck()) return
    if (!hadCheck) router.push(homeRoute.value)
  } catch {
    // error handled in composable
  }
}

async function handleToggleVideo() {
  try {
    await toggleVideo(!videoEnabled.value)
  } catch {
    // error shown via lastError
  }
}

async function handleToggleAudio() {
  try {
    await toggleAudio(!audioEnabled.value)
  } catch {
    // error shown via lastError
  }
}

async function loadAudioDevices() {
  loadingAudioDevices.value = true
  try {
    const devices = await listDevices()
    availableDevices.value = devices
    selectedMicInput.value = devices.selected_audio_input ?? devices.audio_inputs.find(device => device.is_default)?.id ?? devices.audio_inputs[0]?.id ?? null
    selectedAudioOutput.value = devices.selected_audio_output ?? devices.audio_outputs.find(device => device.is_default)?.id ?? devices.audio_outputs[0]?.id ?? null
  } finally {
    loadingAudioDevices.value = false
  }
}

async function openAudioDevices() {
  await loadAudioDevices()
  showAudioDevices.value = true
}

async function applyAudioDevices() {
  applyingAudioDevices.value = true
  try {
    await setAudioDevices(selectedMicInput.value, selectedAudioOutput.value)
    await loadAudioDevices()
    showAudioDevices.value = false
  } finally {
    applyingAudioDevices.value = false
  }
}

async function openCallDevices() {
  await callDevices.refresh().catch(() => undefined)
  showCallDevices.value = true
}

async function handleToggleScreenShare() {
  try {
    await toggleScreenShare(!screenSharing.value)
  } catch {
    // error shown via lastError
  }
}

async function handleSendChat() {
  const text = chatInput.value.trim()
  if (!text) return
  chatInput.value = ''
  try {
    await sendChat(text)
  } catch {
    // error shown via lastError
  }
}

function requestCaptions() {
  if (sharedCaptionsEnabled.value) {
    speech.stop()
    sharedCaptionsEnabled.value = false
  } else {
    showCaptionConsent.value = true
  }
}

function enableSharedCaptions() {
  const started = speech.start((segment) => {
    if (segment.isFinal) sendTranscript(segment.text, segment.confidence).catch(() => undefined)
  })
  sharedCaptionsEnabled.value = started
  if (started) showCaptionConsent.value = false
}

async function handleShowDiagnostics() {
  diagnosticsData.value = await getDiagnostics()
  showDiagnostics.value = true
}

function initials(name: string): string {
  const parts = name.trim().split(/\s+/)
  return (parts.length >= 2 ? (parts[0]![0] ?? '') + (parts[1]![0] ?? '') : name.slice(0, 2)).toUpperCase()
}

function formatChatTime(ts: number) {
  const d = new Date(ts)
  return d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })
}

/** Resolve peer display name: gossip name > status name > short node ID. */
function peerDisplayName(nodeId: string): string {
  if (nodeId === 'self') return t('tutoring.session.you')
  // Prefer real-time gossip name, then status-reported name
  const gossipName = peerNames.value[nodeId]
  if (gossipName) return gossipName
  const peer = peers.value.find(p => p.node_id === nodeId)
  if (peer?.display_name) return peer.display_name
  return nodeId.slice(0, 8) + '...'
}

/** Get initials from a display name (or first 2 chars of node ID). */
function peerInitials(nodeId: string): string {
  const name = peerNames.value[nodeId] || peers.value.find(p => p.node_id === nodeId)?.display_name
  if (name) {
    const parts = name.trim().split(/\s+/)
    if (parts.length >= 2 && parts[0]?.[0] && parts[1]?.[0]) return (parts[0][0] + parts[1][0]).toUpperCase()
    return name.slice(0, 2).toUpperCase()
  }
  return nodeId.slice(0, 2).toUpperCase()
}
</script>

<template>
  <div class="flex h-full min-h-0 flex-col">
    <CallShell v-if="isActive && !closing" :panels="surface.panels" start-closed @panel-change="onPanel">
      <template #status="{ openPanel, phone }">
        <CallStatusStrip :title="stripTitle" :elapsed="formattedDuration" :connection="connectionWord"
          :back-label="isCandidate ? $t('interviews.call.backToRoom') : isInterviewCall ? $t('common.actions.back') : $t('tutoring.session.backToLobby')" @back="router.push(homeRoute)">
          <template #chips>
            <button v-if="checkRunning" class="strip-chip" data-testid="integrity-check-on" @click="openChoices">{{ $t('interviews.call.checksOn') }}</button>
            <button v-if="surface.panels.includes('invite') && sessionStatus?.ticket" class="strip-chip" @click="openPanel('invite')">{{ $t('interviews.shell.panel.invite') }}</button>
          </template>
          <template v-if="isIOS || !isMobilePlatform || !isInterviewCall || isCandidate" #more>
            <button v-if="isCandidate" class="more-item" data-testid="call-own-choices" @click="openChoices">{{ $t('interviews.consent.yourChoices') }}</button>
            <!-- The phone bar gives captions' place to the agenda; captions stay one tap further. -->
            <button v-if="phone && !surface.phone.includes('captions')" class="more-item" data-testid="call-captions" @click="requestCaptions">{{ $t('tutoring.captions.button') }}</button>
            <button v-if="isIOS || !isMobilePlatform" class="more-item" data-testid="call-devices" @click="isIOS ? openAudioDevices() : openCallDevices()">{{ $t('tutoring.device.devices') }}</button>
            <!-- Raw connection details are for tutors, never a candidate. -->
            <button v-if="!isInterviewCall" class="more-item" @click="handleShowDiagnostics">{{ $t('tutoring.session.diagnosticsTitle') }}</button>
          </template>
        </CallStatusStrip>
      </template>

      <template #stage="{ phone }">
        <div class="flex min-h-0 flex-1 flex-col gap-2 p-2">
          <p v-if="latestCaption" class="caption-strip mx-auto w-full max-w-3xl shrink-0 text-center text-sm">
            <span class="me-2 text-xs font-semibold">{{ latestCaption.sender === 'self' ? $t('tutoring.session.you') : (latestCaption.sender_name || peerDisplayName(latestCaption.sender)) }}</span>
            {{ latestCaption.text }}
          </p>
          <p v-if="peers.length === 0" class="shrink-0 rounded-lg border border-dashed border-border px-3 py-2 text-center text-sm text-muted-foreground">
            <template v-if="isInterviewCall">{{ $t('interviews.call.waitingPanel') }}</template>
            <template v-else>{{ $t('tutoring.session.waitingPeers') }}<template v-if="offersInvites"> {{ $t('tutoring.session.shareHint') }}</template></template>
          </p>
          <CallStage v-slot="{ tileStyle, primaryIndex }" :phone="phone" :count="peers.length + 1" :speaking="speakingTiles">
            <LiveParticipantTile
              v-for="(peer, index) in peers"
              :key="peer.node_id"
              :data-primary="index === primaryIndex"
              :speaking="peer.speaking === true"
              :muted="peer.mic_on === false"
              class="shrink-0"
              :style="tileStyle"
              :name="peerDisplayName(peer.node_id)"
              :initials="peerInitials(peer.node_id)"
              :video-src="videoFrames[peer.node_id]"
              :connected="peer.connected"
            />
            <LiveParticipantTile
              class="shrink-0"
              :style="tileStyle"
              :name="selfName"
              :initials="initials(selfName)"
              :video-src="selfVideoSrc"
              :muted="!audioEnabled"
              :data-primary="peers.length === primaryIndex"
              :speaking="selfSpeaking"
              :self="!!profiles.displayName.value"
              :label="$t('interviews.shell.local')"
            >
              <template v-if="selfStreamActive" #video>
                <video ref="selfVideoEl" autoplay muted playsinline class="absolute inset-0 h-full w-full scale-x-[-1] object-contain" />
              </template>
            </LiveParticipantTile>
          </CallStage>
        </div>
      </template>

      <template #controls="{ openPanel, phone }">
        <button v-if="sessionStatus?.requires_guardian && sessionStatus.invitation" class="min-h-12 min-w-12 text-sm underline" @click="handleLeave(true)">{{ t('guardian.safety.leaveBlock') }}</button>
        <LiveSessionControls
          :compact="phone"
          :actions="phone ? surface.phone : surface.desktop"
          :captions-on="sharedCaptionsEnabled"
          can-caption
          :unread-chat="unreadChatCount"
          :audio-enabled="audioEnabled"
          :video-enabled="videoEnabled"
          :screen-sharing="screenSharing"
          :mic-level="micLevel"
          :incoming-level="outputLevel"
          :can-share-screen="!isMobilePlatform"
          :busy="mediaBusy"
          @captions="requestCaptions"
          @panel="openPanel"
          @toggle-audio="handleToggleAudio"
          @toggle-video="handleToggleVideo"
          @toggle-screen-share="handleToggleScreenShare"
          @end="requestLeave"
        />
      </template>

      <template #chat>
        <h2 class="shrink-0 border-b border-border p-3 text-sm font-semibold">{{ $t('interviews.shell.chatAudience') }}</h2>
        <div ref="chatScrollRef" class="min-h-0 flex-1 space-y-2 overflow-y-auto p-3">
          <div v-if="chatMessages.length === 0" class="py-8 text-center">
            <p class="text-sm text-muted-foreground">{{ $t('tutoring.chat.empty') }}</p>
            <p class="mt-1 text-xs text-muted-foreground">{{ $t('tutoring.chat.p2pHint') }}</p>
          </div>
          <!-- A new message rises in (full motion only); input and scroll never wait. -->
          <TransitionGroup name="motion-rise">
            <div v-for="(msg, i) in chatMessages" :key="i" data-call-message class="rounded-lg p-3" :class="msg.sender === 'self' ? 'ms-6 bg-primary/10' : 'me-6 bg-muted'">
              <p class="flex items-center gap-2 text-xs">
                <span class="font-semibold" :class="msg.sender === 'self' ? 'text-primary-text' : 'text-foreground'">{{ msg.sender === 'self' ? $t('tutoring.session.you') : (msg.sender_name || peerDisplayName(msg.sender)) }}</span>
                <span class="text-muted-foreground">{{ formatChatTime(msg.timestamp) }}</span>
              </p>
              <p class="mt-1 whitespace-pre-wrap break-words text-sm text-foreground" v-formula-text="msg.text" />
            </div>
          </TransitionGroup>
        </div>
        <form class="flex shrink-0 gap-2 border-t border-border p-3" @submit.prevent="handleSendChat">
          <input v-model="chatInput" class="input min-w-0 flex-1" maxlength="2000" :placeholder="$t('tutoring.chat.placeholder')" :aria-label="$t('tutoring.chat.placeholder')" />
          <AppButton type="submit" size="sm" :disabled="!chatInput.trim()">{{ $t('interviews.common.send') }}</AppButton>
        </form>
      </template>

      <template #agenda>
        <InterviewAgenda v-if="roundLink || agendaLoading" :agenda="agenda" :loading="agendaLoading" :error="agendaFailed" live
          :elapsed-minutes="Math.floor(elapsedSeconds / 60)" @retry="loadAgenda" />
        <p v-else class="p-3 text-sm text-muted-foreground">{{ $t('interviewBooking.agenda.none') }}</p>
      </template>

      <template #transcript>
        <div class="space-y-2 p-3 text-sm" data-testid="call-transcript">
          <p class="text-foreground">{{ candidateChoices.choices.value?.transcript ? $t('interviewBooking.transcript.chosen') : $t('interviewBooking.transcript.notChosen') }}</p>
          <p class="text-xs text-muted-foreground">{{ $t('interviewBooking.transcript.coming') }}</p>
        </div>
      </template>

      <template #people>
        <h2 class="sr-only">{{ $t('interviews.call.people') }}</h2>
        <ul class="divide-y divide-border px-3 text-sm">
          <li class="py-3">{{ selfName }}<template v-if="profiles.displayName.value"> · {{ $t('tutoring.session.you') }}</template></li>
          <li v-for="peer in peers" :key="peer.node_id" class="flex items-center justify-between gap-2 py-3">
            <span class="min-w-0 truncate">{{ peerDisplayName(peer.node_id) }}</span>
            <span class="shrink-0 text-xs text-muted-foreground">{{ peer.connected ? $t('common.status.connected') : $t('common.status.connecting') }}</span>
          </li>
        </ul>
      </template>

      <template #invite>
        <div class="grid gap-3 p-3">
          <p class="text-sm text-muted-foreground">{{ $t('tutoring.ticketFallback.desc') }}</p>
          <AppButton @click="copyTicket">{{ ticketCopied ? $t('common.actions.copied') : $t('tutoring.session.copyInvite') }}</AppButton>
          <AppButton variant="outline" @click="showQrInvite = true">{{ $t('tutoring.session.qrTitle') }}</AppButton>
        </div>
      </template>
    </CallShell>

    <!-- The candidate's interview is over: what they shared and what comes next, never the waiting room again. -->
    <main v-else-if="closing" class="flex min-h-0 flex-1 justify-center overflow-y-auto p-4 sm:items-center">
      <section class="card h-fit w-full max-w-lg space-y-5 p-6" data-testid="interview-closed">
        <div>
          <h1 class="text-lg font-semibold text-foreground">{{ $t('interviews.call.endedTitle') }}</h1>
          <p class="mt-1.5 text-sm text-muted-foreground">{{ $t('interviews.call.endedBody') }}</p>
        </div>
        <div v-if="unsentHere" data-testid="integrity-unsent">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('tutoring.interviewRoom.check.unsentTitle') }}</h2>
          <p class="mt-1.5 text-sm text-muted-foreground">{{ $t('tutoring.interviewRoom.check.unsentBody') }}</p>
          <AppAlert v-if="interviewCheck.sendError.value" variant="error" class="mt-3">{{ interviewCheck.sendError.value }}</AppAlert>
          <AppButton class="mt-3 min-h-11" variant="secondary" :loading="retrying" @click="retrySend">{{ $t('tutoring.interviewRoom.check.retry') }}</AppButton>
        </div>
        <SharedIntegrityReport v-for="item in shared" :key="item.integrity_session_id" :sent="item" />
        <p v-if="!shared.length && !unsentHere" class="text-sm text-muted-foreground">{{ $t('interviews.call.sharedNothing') }}</p>
        <div class="border-t border-border pt-4">
          <p class="text-sm text-foreground">{{ invitation ? $t('interviews.call.answerWhere', { organisation: invitation.organization }) : $t('interviews.call.answerWhereGeneric') }}</p>
          <AppButton class="mt-3 min-h-11" variant="outline" @click="router.push('/settings/organisations')">{{ $t('interviews.call.openOrganisations') }}</AppButton>
        </div>
      </section>
    </main>

    <!-- Not in this call -->
    <main v-else class="flex min-h-0 flex-1 items-center justify-center overflow-y-auto px-6">
      <div class="max-w-md py-10 text-center">
        <template v-if="isInterviewCall">
          <h1 class="text-sm font-medium text-foreground">{{ $t('interviews.call.notJoinedTitle') }}</h1>
          <p class="mt-1 text-xs text-muted-foreground">{{ $t('interviews.call.notJoinedBody') }}</p>
          <AppButton class="mt-5 min-h-11" @click="router.push(homeRoute)">{{ isCandidate ? $t('interviews.call.backToRoom') : $t('common.actions.back') }}</AppButton>
        </template>
        <template v-else>
          <h1 class="text-sm font-medium text-foreground">{{ $t(sessionEnded ? 'tutoring.session.ended' : 'tutoring.session.notJoinedTitle') }}</h1>
          <p class="mt-1 text-xs text-muted-foreground">{{ $t(sessionEnded ? 'tutoring.session.endedDescription' : 'tutoring.session.notJoinedDescription') }}</p>
          <div class="mt-5 flex flex-wrap justify-center gap-2">
            <AppButton v-if="sessionRecord?.ticket && !sessionEnded && callKind === 'tutoring'" class="min-h-11" :loading="joining" @click="rejoin">{{ $t('tutoring.join.join') }}</AppButton>
            <AppButton class="min-h-11" variant="outline" @click="router.push(homeRoute)">{{ callKind === 'tutoring' ? $t('tutoring.session.backToLobby') : $t('common.actions.back') }}</AppButton>
          </div>
        </template>
      </div>
    </main>

    <p v-if="blockFailed" role="alert">{{ t('guardian.safety.failed') }}</p>

    <!-- Error bar (dismissible) -->
    <div v-if="lastError && !dismissedError" class="flex shrink-0 items-center gap-2 border-t border-destructive/30 bg-destructive/5 px-4 py-1">
      <span class="flex-1 text-xs text-destructive">{{ lastError }}</span>
      <button class="grid size-11 place-items-center rounded-lg text-destructive hover:bg-destructive/10" :aria-label="$t('tutoring.session.dismiss')" @click="dismissedError = true">
        <svg aria-hidden="true" class="size-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" /></svg>
      </button>
    </div>

    <AppModal :open="showLeaveConfirm" :title="$t('tutoring.leave.title')" max-width="24rem" phone-sheet @close="showLeaveConfirm = false">
      <p class="text-sm text-muted-foreground">{{ $t('tutoring.leave.desc') }}</p>
      <template #footer>
        <div class="flex justify-end gap-2">
          <AppButton class="min-h-11" variant="outline" @click="showLeaveConfirm = false">{{ $t('tutoring.leave.stay') }}</AppButton>
          <AppButton class="min-h-11" variant="danger" @click="handleLeave()">{{ $t('tutoring.leave.confirm') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <AppModal :open="showChecks" :title="$t('interviews.call.checksTitle')" max-width="30rem" @close="showChecks = false">
      <p class="text-sm text-muted-foreground">{{ $t('interviews.consent.changeIntro') }}</p>
      <div class="mt-4 space-y-3 text-sm">
        <label class="flex min-h-11 items-start gap-2 text-foreground">
          <input v-model="choiceDraft.transcript" type="checkbox" class="mt-0.5" data-testid="choice-transcript">
          <span>
            {{ $t('interviews.consent.candidateTranscript') }}
            <span class="block text-xs text-muted-foreground">{{ $t('interviews.consent.candidateTranscriptHint') }}</span>
          </span>
        </label>
        <template v-if="checkRunning">
          <div>
            <p class="font-semibold text-foreground">{{ $t('tutoring.interviewRoom.check.running') }}</p>
            <p class="mt-0.5 text-muted-foreground">{{ $t('tutoring.interviewRoom.check.runningHint') }}</p>
          </div>
          <label v-if="sentinel.cameraOptedIn.value" class="flex min-h-11 items-start gap-2 text-foreground">
            <input v-model="choiceDraft.camera" type="checkbox" class="mt-0.5" data-testid="choice-camera">
            <span>
              {{ $t('interviews.call.cameraChecks') }}
              <span class="block text-xs text-muted-foreground">{{ $t('interviews.call.cameraChecksHint') }}</span>
            </span>
          </label>
          <label v-if="interviewCheck.voiceChecks.value" class="flex min-h-11 items-start gap-2 text-foreground">
            <input v-model="choiceDraft.voice" type="checkbox" class="mt-0.5" data-testid="choice-voice">
            <span>
              {{ $t('tutoring.interviewRoom.check.voiceRunning') }}
              <span class="block text-xs text-muted-foreground">{{ $t('tutoring.interviewRoom.check.voiceRunningHint') }}</span>
            </span>
          </label>
          <p class="text-xs text-muted-foreground">{{ $t('interviews.consent.turnOnLater') }}</p>
        </template>
        <AppAlert v-if="choicesError" variant="error">{{ choicesError }}</AppAlert>
      </div>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <AppButton v-if="checkRunning" class="min-h-11" variant="outline" :disabled="savingChoices" data-testid="withdraw-checks" @click="withdrawChecks">
            {{ $t('interviews.consent.withdraw') }}
          </AppButton>
          <AppButton class="min-h-11" :loading="savingChoices" data-testid="save-choices" @click="saveChoices">{{ $t('interviews.consent.save') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <AppModal :open="showCallDevices" :title="$t('tutoring.device.devices')" max-width="28rem" @close="showCallDevices = false">
      <CallDevicePicker
        in-call
        :model-value="deviceChoice"
        :devices="callDevices.devices.value"
        :disabled="mediaBusy"
        @update:model-value="value => Object.assign(deviceChoice, value)"
        @camera-change="camera => setCamera(camera).catch(() => undefined)"
      />
    </AppModal>

    <AppModal :open="showAudioDevices && isIOS" :title="$t('tutoring.audio.title')" max-width="28rem" @close="showAudioDevices = false">
      <p class="text-sm text-muted-foreground">{{ isInterviewCall ? $t('interviews.session.deviceHelp') : $t('tutoring.audio.subtitle') }}</p>
      <p v-if="loadingAudioDevices" class="mt-4 rounded-lg border border-border bg-muted/30 px-3 py-4 text-sm text-muted-foreground">{{ $t('tutoring.audio.loading') }}</p>
      <div v-else class="mt-4 space-y-4">
        <label class="block">
          <span class="text-sm font-medium text-foreground">{{ $t('tutoring.audio.output') }}</span>
          <select v-model="selectedAudioOutput" class="input mt-1">
            <option v-for="device in availableDevices?.audio_outputs ?? []" :key="device.id" :value="device.id">{{ device.name || device.id }}{{ device.is_default ? $t('tutoring.audio.currentSuffix') : '' }}</option>
          </select>
        </label>
        <label class="block">
          <span class="text-sm font-medium text-foreground">{{ $t('tutoring.device.microphone') }}</span>
          <select v-model="selectedMicInput" class="input mt-1">
            <option v-for="device in availableDevices?.audio_inputs ?? []" :key="device.id" :value="device.id">{{ device.name || device.id }}{{ device.is_default ? $t('tutoring.audio.currentSuffix') : '' }}</option>
          </select>
        </label>
        <p class="text-xs text-muted-foreground">{{ $t('tutoring.audio.iosHint') }}</p>
      </div>
      <template #footer>
        <div class="flex justify-end gap-2">
          <AppButton class="min-h-11" variant="outline" @click="showAudioDevices = false">{{ $t('common.actions.cancel') }}</AppButton>
          <AppButton class="min-h-11" :disabled="loadingAudioDevices" :loading="applyingAudioDevices" @click="applyAudioDevices">{{ $t('tutoring.audio.apply') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <AppModal :open="showTicketFallback" :title="$t('tutoring.ticketFallback.title')" max-width="28rem" @close="showTicketFallback = false">
      <p class="text-sm text-muted-foreground">{{ $t('tutoring.ticketFallback.desc') }}</p>
      <textarea
        readonly
        :value="sessionStatus?.ticket ?? ''"
        rows="4"
        :aria-label="$t('tutoring.ticketFallback.title')"
        class="input mt-3 select-all font-mono text-sm"
        @focus="($event.target as HTMLTextAreaElement).select()"
      />
      <template #footer>
        <div class="flex justify-end">
          <AppButton class="min-h-11" @click="showTicketFallback = false">{{ $t('common.actions.done') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <AppModal :open="showQrInvite && !!sessionStatus?.ticket && offersInvites" :title="$t('tutoring.qrInvite.title')" max-width="24rem" @close="showQrInvite = false">
      <p class="text-sm text-muted-foreground">{{ $t('tutoring.qrInvite.desc') }}</p>
      <div class="mt-4 flex justify-center">
        <QrCodeDisplay :value="sessionStatus?.ticket ?? ''" :size="260" />
      </div>
      <template #footer>
        <div class="flex justify-end gap-2">
          <AppButton class="min-h-11" variant="outline" @click="copyTicket">{{ ticketCopied ? $t('common.actions.copied') : $t('tutoring.qrInvite.copy') }}</AppButton>
          <AppButton class="min-h-11" @click="showQrInvite = false">{{ $t('common.actions.done') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <LiveDiagnosticsModal
      :open="showDiagnostics"
      :diagnostics="diagnosticsData"
      @close="showDiagnostics = false"
      @refresh="handleShowDiagnostics"
    />

    <AppModal :open="showCaptionConsent" :title="$t('tutoring.captions.title')" max-width="28rem" @close="showCaptionConsent = false">
      <p class="text-sm leading-relaxed text-muted-foreground">{{ isInterviewCall ? $t('tutoring.captions.descriptionInterview') : $t('tutoring.captions.description') }}</p>
      <p v-if="!speech.locallyAvailable.value" class="mt-4 rounded-lg border border-warning/30 bg-warning/10 p-3 text-xs text-warning-text">{{ $t('tutoring.captions.unavailable') }}</p>
      <p v-if="speech.error.value" class="mt-2 text-xs text-destructive">{{ speech.error.value }}</p>
      <template #footer>
        <div class="flex justify-end gap-2">
          <AppButton class="min-h-11" variant="outline" @click="showCaptionConsent = false">{{ $t('tutoring.captions.cancel') }}</AppButton>
          <AppButton class="min-h-11" :disabled="!speech.locallyAvailable.value" @click="enableSharedCaptions">{{ $t('tutoring.captions.enable') }}</AppButton>
        </div>
      </template>
    </AppModal>
  </div>
</template>

<style scoped>
.strip-chip { min-height: 44px; min-width: 44px; border-radius: var(--radius-lg); padding-inline: .5rem; font-size: .75rem; font-weight: 500; color: var(--app-primary-ink); }
.strip-chip:hover, .strip-chip:focus-visible { background: var(--app-muted); }
.more-item { min-height: 44px; padding-inline: .75rem; text-align: start; }
.more-item:hover, .more-item:focus-visible { background: var(--app-muted); }
.caption-strip { border-radius: var(--radius-lg); background: rgb(0 0 0 / 75%); padding: .5rem 1rem; color: white; }
</style>
