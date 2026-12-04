<script setup lang="ts">
import { ref, computed, onMounted, onUnmounted, watch, nextTick } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useInterviewCheck } from '@/composables/useInterviewCheck'
import { useSentinel } from '@/composables/useSentinel'
import { useLocalSpeechRecognition } from '@/composables/useLocalSpeechRecognition'
import { usePlatform } from '@/composables/usePlatform'
import { LiveDiagnosticsModal, VideoGrid } from '@/components/live'
import QrCodeDisplay from '@/components/tutoring/QrCodeDisplay.vue'
import type { DeviceList } from '@/types'
import type { SentinelFrame } from '@/utils/sentinel/frame'
import { openCameraPreview } from '@/utils/callCamera'
import { callHome, sharesInvites } from '@/utils/callKinds'
import { useCallDevices } from '@/composables/useCallDevices'
import CallDevicePicker from '@/components/live/CallDevicePicker.vue'

const { t } = useI18n()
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

const sessionId = computed(() => route.params.id as string)
const ticketCopied = ref(false)
const showLeaveConfirm = ref(false)
const showChat = ref(false)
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

// Sync chat panel state with the composable's unread counter
watch(showChat, (open) => {
  setChatOpen(open)
})

// Reset dismissed error when a new error occurs
watch(() => lastError.value, () => {
  dismissedError.value = false
})

const isActive = computed(() => sessionStatus.value?.session_id === sessionId.value)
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
const sessionTitle = computed(() => isActive.value ? sessionStatus.value?.session_title ?? '' : sessionRecord.value?.title ?? t('tutoring.header.title'))
const joining = ref(false)
async function rejoin() {
  // Only open tutoring rejoins from here; other kinds rejoin from their own
  // screen, which runs their consent and checks first.
  if (!sessionRecord.value?.ticket || sessionEnded.value || callKind.value !== 'tutoring') return
  joining.value = true
  try { const joined = await joinRoom(sessionRecord.value.ticket, sessionRecord.value.title); await router.replace(`/tutoring/${joined.id}`) } catch { /* useTutoringRoom exposes the error in lastError. */ } finally { joining.value = false }
}
const peers = computed(() => sessionStatus.value?.peers ?? [])
const peerCount = computed(() => peers.value.length)
const connectedPeerCount = computed(() => peers.value.filter(p => p.connected).length)
const videoEnabled = computed(() => sessionStatus.value?.video_enabled ?? false)
const audioEnabled = computed(() => sessionStatus.value?.audio_enabled ?? false)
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
const selfVideoElMobile = ref<HTMLVideoElement | null>(null)
const selfVideoElDesktop = ref<HTMLVideoElement | null>(null)
const selfStream = ref<MediaStream | null>(null)
const selfStreamActive = computed(() => selfStream.value !== null && !screenSharing.value)

async function attachSelfStream() {
  const stream = selfStream.value
  if (!stream) return
  await nextTick()
  for (const el of [selfVideoElMobile.value, selfVideoElDesktop.value]) {
    if (el && el.srcObject !== stream) {
      el.srcObject = stream
      el.play().catch(() => { /* autoplay policy — muted should avoid this */ })
    }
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
    const stream = await openCameraPreview(cameraName)
    if (!stream) return
    if (selfStream.value || cameraNameNow.value !== cameraName) {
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
  const stream = selfStream.value
  if (!stream) return
  for (const track of stream.getTracks()) track.stop()
  selfStream.value = null
  for (const el of [selfVideoElMobile.value, selfVideoElDesktop.value]) {
    if (el) el.srcObject = null
  }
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
  if (selfStreamActive.value) return selfVideoElDesktop.value ?? selfVideoElMobile.value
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

/** Leaving ends the check, sends its result, and goes back to the interview. */
async function finishCheck(): Promise<boolean> {
  if (!checkRunning.value) return false
  stopCheckCamera()
  const next = await interviewCheck.finish()
  if (next) await router.push(next)
  return next !== null
}

// The panel can end the room too; the check ends with it.
watch(sessionEnded, (ended) => {
  if (ended) void finishCheck()
})

// Re-attach when template refs appear (e.g. after mobile/desktop toggle).
watch([selfVideoElMobile, selfVideoElDesktop], () => {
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

const connectionQualityLabel = computed(() => {
  switch (connectionQuality.value) {
    case 'good': return t('tutoring.session.quality.good')
    case 'fair': return t('tutoring.session.quality.fair')
    case 'poor': return t('tutoring.session.quality.poor')
    default: return t('tutoring.session.quality.none')
  }
})

const connectionQualityColor = computed(() => {
  switch (connectionQuality.value) {
    case 'good': return 'text-success'
    case 'fair': return 'text-warning-text'
    case 'poor': return 'text-destructive'
    default: return 'text-muted-foreground'
  }
})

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

async function handleLeave() {
  try {
    // The panel ending the room can finish the check first; it then also
    // takes the candidate back to the interview.
    const hadCheck = checkRunning.value
    await leaveRoom()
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
  <div
    class="flex flex-col"
    style="height: calc(100vh - 4rem); height: calc(100dvh - 4rem); padding-top: env(safe-area-inset-top); padding-bottom: env(safe-area-inset-bottom);"
  >
    <!-- Top bar -->
    <div class="flex items-center justify-between border-b border-border px-3 py-2.5 sm:px-4 sm:py-3 shrink-0 gap-2">
      <div class="flex items-center gap-2 sm:gap-3 min-w-0">
        <button
          class="flex items-center gap-1 rounded-lg px-1.5 py-1 sm:px-2 sm:py-1.5 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          @click="router.push(homeRoute)"
        >
          <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
          </svg>
          <span class="hidden sm:inline">{{ $t('common.actions.back') }}</span>
        </button>

        <div class="h-4 w-px bg-border hidden sm:block" />

        <div class="flex items-center gap-1.5 sm:gap-2 min-w-0">
          <span class="relative flex h-2.5 w-2.5 shrink-0" v-if="isActive">
            <span class="absolute inline-flex h-full w-full animate-ping rounded-full bg-success opacity-75" />
            <span class="relative inline-flex h-2.5 w-2.5 rounded-full bg-success" />
          </span>
          <span v-else class="h-2.5 w-2.5 rounded-full bg-muted-foreground/30 shrink-0" />
          <span class="text-xs sm:text-sm font-medium text-foreground truncate max-w-[120px] sm:max-w-[200px]" :title="sessionTitle">
            {{ sessionTitle }}
          </span>
          <span
            v-if="checkRunning"
            class="rounded-full bg-primary/10 px-2 py-0.5 text-[0.65rem] sm:text-xs font-medium text-primary whitespace-nowrap"
            :title="$t('tutoring.interviewRoom.check.runningHint')"
            data-testid="integrity-check-on"
          >{{ $t('tutoring.interviewRoom.check.running') }}</span>
          <span
            v-if="checkRunning && interviewCheck.voiceChecks.value"
            class="rounded-full bg-primary/10 px-2 py-0.5 text-[0.65rem] sm:text-xs font-medium text-primary whitespace-nowrap"
            :title="$t('tutoring.interviewRoom.check.voiceRunningHint')"
            data-testid="voice-checks-on"
          >{{ $t('tutoring.interviewRoom.check.voiceRunning') }}</span>
          <!-- Duration timer -->
          <span v-if="isActive" class="rounded bg-muted px-1 sm:px-1.5 py-0.5 text-[0.65rem] sm:text-xs font-mono text-muted-foreground tabular-nums">
            {{ formattedDuration }}
          </span>
          <!-- Connection quality indicator -->
          <div v-if="isActive" class="flex items-center gap-0.5" :title="$t('tutoring.session.connectionTooltip', { quality: connectionQualityLabel })">
            <svg class="h-3.5 w-3.5" :class="connectionQualityColor" viewBox="0 0 20 20" fill="currentColor">
              <rect x="2" y="14" width="3" height="4" rx="0.5" :opacity="connectionQuality !== 'none' ? 1 : 0.3" />
              <rect x="7" y="10" width="3" height="8" rx="0.5" :opacity="connectionQuality === 'good' || connectionQuality === 'fair' ? 1 : 0.3" />
              <rect x="12" y="6" width="3" height="12" rx="0.5" :opacity="connectionQuality === 'good' || connectionQuality === 'fair' ? 1 : 0.3" />
              <rect x="17" y="2" width="3" height="16" rx="0.5" :opacity="connectionQuality === 'good' ? 1 : 0.3" />
            </svg>
          </div>
        </div>
      </div>

      <div class="flex items-center gap-1.5 sm:gap-2 shrink-0">
        <!-- Peer count -->
        <div class="flex items-center gap-1 sm:gap-1.5 rounded-lg bg-muted px-2 sm:px-2.5 py-1.5 text-xs font-medium text-muted-foreground">
          <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 19.128a9.38 9.38 0 002.625.372 9.337 9.337 0 004.121-.952 4.125 4.125 0 00-7.533-2.493M15 19.128v-.003c0-1.113-.285-2.16-.786-3.07M15 19.128H9m6 0a5.97 5.97 0 00-.786-3.07M9 19.128v-.003c0-1.113.285-2.16.786-3.07M9 19.128H3.375a4.125 4.125 0 01-.003-8.25 4.125 4.125 0 017.533-2.493M9 19.128a5.97 5.97 0 01.786-3.07" />
          </svg>
          <span class="hidden sm:inline">{{ $t('tutoring.session.peersCount', { connected: connectedPeerCount, total: peerCount }) }}</span>
          <span class="sm:hidden">{{ connectedPeerCount }}</span>
        </div>

        <!-- Diagnostics button -->
        <button
          v-if="isActive"
          class="flex items-center gap-1 rounded-lg border border-border px-1.5 py-1.5 text-xs text-muted-foreground pressable hover:bg-muted hover:text-foreground"
          @click="handleShowDiagnostics"
          :title="$t('tutoring.session.diagnosticsTitle')"
        >
          <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M9.75 3.104v5.714a2.25 2.25 0 01-.659 1.591L5 14.5M9.75 3.104c-.251.023-.501.05-.75.082m.75-.082a24.301 24.301 0 014.5 0m0 0v5.714c0 .597.237 1.17.659 1.591L19.8 15.3M14.25 3.104c.251.023.501.05.75.082M19.8 15.3l-1.57.393A9.065 9.065 0 0112 15a9.065 9.065 0 00-6.23.693L5 14.5m14.8.8l1.402 1.402c1.232 1.232.65 3.318-1.067 3.611l-.772.13c-1.687.282-3.404.418-5.129.418s-3.442-.136-5.129-.418l-.772-.131c-1.716-.293-2.299-2.379-1.067-3.61L5 14.5" />
          </svg>
        </button>

        <button
          v-if="isActive && isIOS"
          class="flex items-center gap-1 rounded-lg border border-border px-2 py-1.5 text-xs text-foreground pressable hover:bg-muted"
          @click="openAudioDevices"
          :title="$t('tutoring.session.audioDevicesTitle')"
        >
          <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M3 10.5h2.25m13.5 0H21m-15.75 4.5H6a2.25 2.25 0 012.25-2.25h7.5A2.25 2.25 0 0118 15h.75M7.5 10.5V8.25A2.25 2.25 0 019.75 6h4.5A2.25 2.25 0 0116.5 8.25v2.25m-9 0h9" />
          </svg>
          <span class="hidden sm:inline">{{ $t('tutoring.session.audioLabel') }}</span>
        </button>
        <button
          v-if="isActive && !isMobilePlatform"
          class="flex items-center gap-1 rounded-lg border border-border px-2 py-1.5 text-xs text-foreground pressable hover:bg-muted"
          data-testid="call-devices"
          @click="openCallDevices"
        >
          <span>{{ $t('tutoring.device.devices') }}</span>
        </button>

        <!-- Copy ticket -->
        <button
          v-if="isActive && sessionStatus?.ticket && offersInvites"
          class="flex items-center gap-1.5 rounded-lg border border-border px-2 sm:px-2.5 py-1.5 text-xs font-medium text-foreground pressable hover:bg-muted"
          @click="copyTicket"
          :title="ticketCopied ? $t('common.actions.copied') : $t('tutoring.session.copyInviteTitle')"
        >
          <svg v-if="!ticketCopied" class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15.666 3.888A2.25 2.25 0 0013.5 2.25h-3c-1.03 0-1.9.693-2.166 1.638m7.332 0c.055.194.084.4.084.612v0a.75.75 0 01-.75.75H9.75a.75.75 0 01-.75-.75v0c0-.212.03-.418.084-.612m7.332 0c.646.049 1.288.11 1.927.184 1.1.128 1.907 1.077 1.907 2.185V19.5a2.25 2.25 0 01-2.25 2.25H6.75A2.25 2.25 0 014.5 19.5V6.257c0-1.108.806-2.057 1.907-2.185a48.208 48.208 0 011.927-.184" />
          </svg>
          <svg v-else class="h-3.5 w-3.5 text-success" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M4.5 12.75l6 6 9-13.5" />
          </svg>
          <span class="hidden sm:inline">{{ ticketCopied ? $t('common.actions.copied') : $t('tutoring.session.copyInvite') }}</span>
        </button>

        <!-- Show QR invite -->
        <button
          v-if="isActive && sessionStatus?.ticket && offersInvites"
          class="flex items-center gap-1.5 rounded-lg border border-border px-2 sm:px-2.5 py-1.5 text-xs font-medium text-foreground pressable hover:bg-muted"
          @click="showQrInvite = true"
          :title="$t('tutoring.session.qrTitle')"
        >
          <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M3.75 4.875c0-.621.504-1.125 1.125-1.125h4.5c.621 0 1.125.504 1.125 1.125v4.5c0 .621-.504 1.125-1.125 1.125h-4.5A1.125 1.125 0 013.75 9.375v-4.5zM3.75 14.625c0-.621.504-1.125 1.125-1.125h4.5c.621 0 1.125.504 1.125 1.125v4.5c0 .621-.504 1.125-1.125 1.125h-4.5a1.125 1.125 0 01-1.125-1.125v-4.5zM13.5 4.875c0-.621.504-1.125 1.125-1.125h4.5c.621 0 1.125.504 1.125 1.125v4.5c0 .621-.504 1.125-1.125 1.125h-4.5A1.125 1.125 0 0113.5 9.375v-4.5z" />
            <path stroke-linecap="round" stroke-linejoin="round" d="M6.75 6.75h.75v.75h-.75v-.75zM6.75 16.5h.75v.75h-.75v-.75zM16.5 6.75h.75v.75h-.75v-.75zM13.5 13.5h.75v.75h-.75v-.75zM13.5 19.5h.75v.75h-.75v-.75zM19.5 13.5h.75v.75h-.75v-.75zM19.5 19.5h.75v.75h-.75v-.75zM16.5 16.5h.75v.75h-.75v-.75z" />
          </svg>
          <span class="hidden sm:inline">{{ $t('tutoring.session.qr') }}</span>
        </button>

        <!-- Chat toggle -->
        <button
          v-if="isActive"
          class="relative flex items-center gap-1 sm:gap-1.5 rounded-lg border border-border px-2 sm:px-2.5 py-1.5 text-xs font-medium pressable"
          :class="showChat ? 'bg-primary text-primary-foreground border-primary' : 'text-foreground hover:bg-muted'"
          @click="showChat = !showChat"
        >
          <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M8.625 9.75a.375.375 0 11-.75 0 .375.375 0 01.75 0zm0 0H8.25m4.125 0a.375.375 0 11-.75 0 .375.375 0 01.75 0zm0 0H12m4.125 0a.375.375 0 11-.75 0 .375.375 0 01.75 0zm0 0h-.375m-13.5 3.01c0 1.6 1.123 2.994 2.707 3.227 1.087.16 2.185.283 3.293.369V21l4.184-4.183a1.14 1.14 0 01.778-.332 48.294 48.294 0 005.83-.498c1.585-.233 2.708-1.626 2.708-3.228V6.741c0-1.602-1.123-2.995-2.707-3.228A48.394 48.394 0 0012 3c-2.392 0-4.744.175-7.043.513C3.373 3.746 2.25 5.14 2.25 6.741v6.018z" />
          </svg>
          <span class="hidden sm:inline">{{ $t('tutoring.session.chat') }}</span>
          <!-- Unread badge -->
          <span
            v-if="unreadChatCount > 0 && !showChat"
            class="absolute -top-1.5 -end-1.5 flex h-4 min-w-[1rem] items-center justify-center rounded-full bg-destructive px-1 text-[0.6rem] font-bold text-destructive-foreground"
          >
            {{ unreadChatCount > 99 ? '99+' : unreadChatCount }}
          </span>
        </button>

        <button
          v-if="isActive"
          class="flex items-center gap-1 rounded-lg border border-border px-2 py-1.5 text-xs font-medium pressable"
          :class="sharedCaptionsEnabled ? 'border-primary bg-primary/10 text-primary' : 'text-foreground hover:bg-muted'"
          :title="sharedCaptionsEnabled ? $t('tutoring.captions.stopTitle') : $t('tutoring.captions.startTitle')"
          @click="requestCaptions"
        >
          <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="M7.5 8.25h-1.875A2.625 2.625 0 003 10.875v2.25a2.625 2.625 0 002.625 2.625H7.5m9-7.5h1.875A2.625 2.625 0 0121 10.875v2.25a2.625 2.625 0 01-2.625 2.625H16.5M8.25 12h7.5" /></svg>
          <span class="hidden sm:inline">{{ $t('tutoring.captions.button') }}</span>
        </button>

        <!-- Leave -->
        <button
          v-if="isActive"
          class="flex items-center gap-1 sm:gap-1.5 rounded-lg bg-destructive px-2.5 sm:px-3 py-1.5 text-xs font-medium text-destructive-foreground pressable hover:bg-destructive/90"
          @click="showLeaveConfirm = true"
        >
          <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15.75 9V5.25A2.25 2.25 0 0013.5 3h-6a2.25 2.25 0 00-2.25 2.25v13.5A2.25 2.25 0 007.5 21h6a2.25 2.25 0 002.25-2.25V15M12 9l-3 3m0 0l3 3m-3-3h12.75" />
          </svg>
          <span class="hidden sm:inline">{{ $t('tutoring.controls.leave') }}</span>
        </button>
      </div>
    </div>

    <!-- Main content area with optional chat sidebar -->
    <div class="flex flex-1 overflow-hidden">
      <!-- Video / Audio area -->
      <div class="flex min-h-0 flex-1 flex-col" :class="showChat ? 'border-e border-border' : ''">
        <div v-if="isActive" class="flex min-h-0 flex-1 flex-col p-4">
          <div v-if="latestCaption" class="mx-auto mb-3 w-full max-w-3xl shrink-0 rounded-xl bg-black/75 px-4 py-2 text-center text-sm text-white shadow-lg backdrop-blur-sm">
            <span class="me-2 text-xs font-semibold text-white/70">{{ latestCaption.sender === 'self' ? $t('tutoring.session.you') : (latestCaption.sender_name || peerDisplayName(latestCaption.sender)) }}</span>
            {{ latestCaption.text }}
          </div>
          <!-- Every participant, this device included, gets an equal tile sized
               to fill the stage (VideoGrid). -->
          <div class="flex min-h-0 w-full flex-1 flex-col gap-4">

            <!-- ═══ MOBILE: Video + audio UI ═══ -->
            <template v-if="isMobilePlatform">
              <VideoGrid v-slot="{ tileStyle }" class="min-h-0 flex-1" :count="peers.length + 1">
                <!-- Self video / camera preview -->
                <div class="relative shrink-0 overflow-hidden rounded-2xl border border-border bg-card" :style="tileStyle">
                  <!-- Native MediaStream self-preview (camera) — no IPC round-trip -->
                  <video
                    v-if="selfStreamActive"
                    ref="selfVideoElMobile"
                    autoplay
                    muted
                    playsinline
                    class="absolute inset-0 h-full w-full object-cover scale-x-[-1]"
                  />
                  <!-- JPEG bridge fallback (screen share self-view) -->
                  <img
                    v-else-if="selfVideoSrc"
                    :src="selfVideoSrc"
                    class="absolute inset-0 h-full w-full object-cover"
                    :alt="$t('tutoring.session.selfPreviewAlt')"
                  />
                  <!-- Fallback: audio-only circular indicator -->
                  <div v-else class="absolute inset-0 flex flex-col items-center justify-center gap-4">
                    <div class="relative">
                      <div
                        class="flex h-20 w-20 items-center justify-center rounded-full border-2 transition-colors"
                        :class="videoEnabled ? 'border-primary/40 bg-primary/5' : audioEnabled ? 'border-success/40 bg-success/5' : 'border-destructive/40 bg-destructive/5'"
                      >
                        <svg v-if="videoEnabled" class="h-8 w-8 text-primary" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                          <path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" />
                        </svg>
                        <svg v-else-if="audioEnabled" class="h-8 w-8 text-success" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                          <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
                        </svg>
                        <svg v-else class="h-8 w-8 text-destructive" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                          <path stroke-linecap="round" stroke-linejoin="round" d="M15.75 10.5l4.72-4.72a.75.75 0 011.28.53v11.38a.75.75 0 01-1.28.53l-4.72-4.72M12 18.75H4.5a2.25 2.25 0 01-2.25-2.25V9m12.841 9.091L16.5 19.5m-1.409-1.409c.407-.407.659-.97.659-1.591v-9a2.25 2.25 0 00-2.25-2.25h-9c-.621 0-1.184.252-1.591.659m12.182 12.182L2.909 5.909M1.5 4.5l1.409 1.409" />
                        </svg>
                      </div>
                      <!-- VU ring on fallback -->
                      <svg
                        v-if="audioEnabled && micLevel > 0.02"
                        class="absolute inset-0 h-20 w-20 -rotate-90 pointer-events-none"
                        viewBox="0 0 80 80"
                      >
                        <circle
                          cx="40" cy="40" r="38"
                          fill="none"
                          :stroke="micLevel > 0.8 ? '#f97316' : '#22c55e'"
                          stroke-width="3"
                          :stroke-dasharray="`${micLevel * 238.8} 238.8`"
                          stroke-linecap="round"
                          class="transition-[stroke-dasharray,stroke] duration-(--duration-fast)"
                        />
                      </svg>
                    </div>
                    <div class="text-center">
                      <p class="text-sm font-medium text-foreground">{{ $t('tutoring.session.you') }}</p>
                      <p class="text-xs text-muted-foreground">
                        {{ videoEnabled ? $t('tutoring.session.startingCamera') : $t('tutoring.session.cameraOff') }}
                      </p>
                    </div>
                  </div>

                  <!-- Status overlay -->
                  <div class="absolute bottom-3 start-3 flex items-center gap-2 rounded-lg bg-black/60 px-3 py-1.5 backdrop-blur-sm">
                    <span class="relative flex h-2 w-2" v-if="videoEnabled">
                      <span class="absolute inline-flex h-full w-full animate-ping rounded-full bg-success opacity-75" />
                      <span class="relative inline-flex h-2 w-2 rounded-full bg-success" />
                    </span>
                    <span v-else class="h-2 w-2 rounded-full bg-muted-foreground/50" />
                    <span class="text-xs font-medium text-white">{{ $t('tutoring.session.you') }}</span>
                  </div>

                  <!-- Audio indicator overlay -->
                  <div class="absolute bottom-3 end-3 flex items-center gap-1.5 rounded-lg bg-black/60 px-2 py-1 backdrop-blur-sm">
                    <svg v-if="audioEnabled" class="h-3 w-3 text-success" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
                    </svg>
                    <svg v-else class="h-3 w-3 text-destructive" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
                      <line x1="3" y1="3" x2="21" y2="21" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
                    </svg>
                    <div v-if="audioEnabled" class="flex items-end gap-[2px] h-3">
                      <div
                        v-for="i in 5"
                        :key="i"
                        class="w-[2.5px] rounded-[1px] transition-[height,background-color] duration-(--duration-fast)"
                        :style="{ height: micLevel >= (i * 0.18) ? `${3 + i * 1.8}px` : '2px' }"
                        :class="[
                          micLevel >= (i * 0.18)
                            ? (i <= 3 ? 'bg-success' : i === 4 ? 'bg-warning' : 'bg-destructive')
                            : 'bg-white/20',
                        ]"
                      />
                    </div>
                    <span v-else class="text-[0.6rem] font-medium text-white">{{ $t('tutoring.session.muted') }}</span>
                  </div>
                </div>

                <!-- Participants (video + audio) -->
                  <div
                    v-for="peer in peers"
                    :key="peer.node_id"
                    class="relative shrink-0 overflow-hidden rounded-xl border border-border bg-card"
                    :style="tileStyle"
                  >
                    <!-- Rendered video frame from Rust bridge -->
                    <img
                      v-if="videoFrames[peer.node_id]"
                      :src="videoFrames[peer.node_id]"
                      class="absolute inset-0 h-full w-full object-cover"
                      :alt="$t('tutoring.session.peerVideoAlt', { name: peerDisplayName(peer.node_id) })"
                    />
                    <!-- Audio-only peer card (no video frames) -->
                    <div v-else class="absolute inset-0 flex items-center justify-center gap-3 p-4">
                      <div class="flex h-12 w-12 items-center justify-center rounded-full bg-muted text-lg font-bold text-foreground shrink-0">
                        {{ peerInitials(peer.node_id) }}
                      </div>
                      <div class="flex-1 min-w-0">
                        <p class="text-sm font-medium text-foreground truncate">
                          {{ peer.connected ? peerDisplayName(peer.node_id) : $t('common.status.connecting') }}
                        </p>
                        <div class="flex items-center gap-1.5 mt-0.5">
                          <span
                            class="h-1.5 w-1.5 rounded-full shrink-0"
                            :class="peer.connected ? 'bg-success' : 'bg-warning'"
                          />
                          <span class="text-xs text-muted-foreground">
                            {{ peer.connected ? $t('common.status.connected') : $t('common.status.connecting') }}
                          </span>
                        </div>
                      </div>
                    </div>
                    <!-- Peer status overlay (shown over video) -->
                    <div v-if="videoFrames[peer.node_id]" class="absolute bottom-2 start-2 flex items-center gap-1.5 rounded bg-black/60 px-2 py-1 backdrop-blur-sm">
                      <span
                        class="h-1.5 w-1.5 rounded-full"
                        :class="peer.connected ? 'bg-success' : 'bg-warning'"
                      />
                      <span class="text-[0.6rem] font-medium text-white">
                        {{ peer.connected ? peerDisplayName(peer.node_id) : $t('common.status.connecting') }}
                      </span>
                    </div>
                    <!-- Speaker VU indicator -->
                    <div v-if="peers.length === 1 && outputLevel > 0.05" class="flex items-center gap-1 shrink-0" :class="videoFrames[peer.node_id] ? 'absolute bottom-2 end-2 rounded bg-black/60 px-1.5 py-1 backdrop-blur-sm' : 'absolute end-4 top-1/2 -translate-y-1/2'">
                      <svg class="h-4 w-4 text-blue-400" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M19.114 5.636a9 9 0 010 12.728M16.463 8.288a5.25 5.25 0 010 7.424M6.75 8.25l4.72-4.72a.75.75 0 011.28.53v15.88a.75.75 0 01-1.28.53l-4.72-4.72H4.51c-.88 0-1.704-.507-1.938-1.354A9.01 9.01 0 012.25 12c0-.83.112-1.633.322-2.396C2.806 8.756 3.63 8.25 4.51 8.25H6.75z" />
                      </svg>
                      <div class="flex items-end gap-[2px] h-4">
                        <div
                          v-for="i in 4"
                          :key="i"
                          class="w-[2.5px] rounded-[1px] transition-[height,background-color] duration-(--duration-fast)"
                          :style="{ height: outputLevel >= (i * 0.2) ? `${3 + i * 2}px` : '2px' }"
                          :class="[
                            outputLevel >= (i * 0.2)
                              ? (i <= 2 ? 'bg-blue-400' : i === 3 ? 'bg-warning' : 'bg-destructive')
                              : 'bg-muted-foreground/20',
                          ]"
                        />
                      </div>
                    </div>
                  </div>
              </VideoGrid>

              <!-- No peers yet (mobile) -->
              <div v-if="peers.length === 0" class="shrink-0 rounded-xl border border-dashed border-border/60 bg-muted/10 p-4 text-center">
                <svg class="mx-auto h-8 w-8 text-muted-foreground/30" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M18 18.72a9.094 9.094 0 003.741-.479 3 3 0 00-4.682-2.72m.94 3.198l.001.031c0 .225-.012.447-.037.666A11.944 11.944 0 0112 21c-2.17 0-4.207-.576-5.963-1.584A6.062 6.062 0 016 18.719m12 0a5.971 5.971 0 00-.941-3.197m0 0A5.995 5.995 0 0012 12.75a5.995 5.995 0 00-5.058 2.772m0 0a3 3 0 00-4.681 2.72 8.986 8.986 0 003.74.477m.94-3.197a5.971 5.971 0 00-.94 3.197M15 6.75a3 3 0 11-6 0 3 3 0 016 0zm6 3a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0zm-13.5 0a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0z" />
                </svg>
                <p class="mt-3 text-sm text-muted-foreground">{{ $t('tutoring.session.waitingPeers') }}</p>
                <p class="mt-1 text-xs text-muted-foreground/70">{{ $t('tutoring.session.shareHint') }}</p>
              </div>
            </template>

            <!-- ═══ DESKTOP: Full video + audio UI ═══ -->
            <template v-else>
              <VideoGrid v-slot="{ tileStyle }" class="min-h-0 flex-1" :count="peers.length + 1">
                <!-- Self video / camera status -->
                <div class="relative shrink-0 overflow-hidden rounded-2xl border border-border bg-card shadow-sm" :style="tileStyle">
                  <!-- Native MediaStream self-preview (camera) — no IPC round-trip -->
                  <video
                    v-if="selfStreamActive"
                    ref="selfVideoElDesktop"
                    autoplay
                    muted
                    playsinline
                    class="absolute inset-0 h-full w-full object-cover scale-x-[-1]"
                  />
                  <!-- JPEG bridge fallback (screen share self-view) -->
                  <img
                    v-else-if="selfVideoSrc"
                    :src="selfVideoSrc"
                    class="absolute inset-0 h-full w-full object-cover"
                    :alt="$t('tutoring.session.selfPreviewAlt')"
                  />
                  <!-- Fallback placeholder when no video frames -->
                  <div v-else class="absolute inset-0 flex flex-col items-center justify-center gap-3 text-muted-foreground">
                    <svg class="h-12 w-12 opacity-30" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1">
                      <path v-if="!screenSharing" stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" />
                      <path v-else stroke-linecap="round" stroke-linejoin="round" d="M9 17.25v1.007a3 3 0 01-.879 2.122L7.5 21h9l-.621-.621A3 3 0 0115 18.257V17.25m6-12V15a2.25 2.25 0 01-2.25 2.25H5.25A2.25 2.25 0 013 15V5.25m18 0A2.25 2.25 0 0018.75 3H5.25A2.25 2.25 0 003 5.25m18 0V12a9 9 0 01-9 9m9-15V12a9 9 0 01-9 9m0 0a9 9 0 01-9-9V5.25" />
                    </svg>
                    <div class="text-center">
                      <p class="text-sm font-medium">
                        {{ screenSharing ? $t('tutoring.session.screenSharingActive') : videoEnabled ? $t('tutoring.session.startingCamera') : $t('tutoring.session.cameraOff') }}
                      </p>
                      <p class="text-xs opacity-70">
                        {{ screenSharing ? $t('tutoring.session.screenShareDesc') : videoEnabled ? $t('tutoring.session.waitingFrame') : $t('tutoring.session.enableCameraHint') }}
                      </p>
                    </div>
                  </div>

                  <!-- Status overlay -->
                  <div class="absolute bottom-3 start-3 flex items-center gap-2 rounded-lg bg-black/60 px-3 py-1.5 backdrop-blur-sm">
                    <span class="relative flex h-2 w-2" v-if="videoEnabled || screenSharing">
                      <span class="absolute inline-flex h-full w-full animate-ping rounded-full bg-success opacity-75" />
                      <span class="relative inline-flex h-2 w-2 rounded-full bg-success" />
                    </span>
                    <span v-else class="h-2 w-2 rounded-full bg-muted-foreground/50" />
                    <span class="text-xs font-medium text-white">{{ $t('tutoring.session.you') }}</span>
                  </div>

                  <!-- Audio indicator with VU meter -->
                  <div class="absolute bottom-3 end-3 flex items-center gap-1.5 rounded-lg bg-black/60 px-2 py-1 backdrop-blur-sm">
                    <svg v-if="audioEnabled" class="h-3 w-3 text-success" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
                    </svg>
                    <svg v-else class="h-3 w-3 text-destructive" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
                      <line x1="3" y1="3" x2="21" y2="21" stroke="currentColor" stroke-width="2" stroke-linecap="round" />
                    </svg>
                    <!-- VU meter bars -->
                    <div v-if="audioEnabled" class="flex items-end gap-[2px] h-3">
                      <div
                        v-for="i in 5"
                        :key="i"
                        class="w-[2.5px] rounded-[1px] transition-[height,background-color] duration-(--duration-fast)"
                        :style="{ height: micLevel >= (i * 0.18) ? `${3 + i * 1.8}px` : '2px' }"
                        :class="[
                          micLevel >= (i * 0.18)
                            ? (i <= 3 ? 'bg-success' : i === 4 ? 'bg-warning' : 'bg-destructive')
                            : 'bg-white/20',
                        ]"
                      />
                    </div>
                    <span v-else class="text-[0.6rem] font-medium text-white">{{ $t('tutoring.session.muted') }}</span>
                  </div>
                </div>

                <!-- Participants -->
                  <div
                    v-for="peer in peers"
                    :key="peer.node_id"
                    class="relative shrink-0 overflow-hidden rounded-xl border border-border bg-card"
                    :style="tileStyle"
                  >
                    <!-- Rendered video frame from Rust bridge -->
                    <img
                      v-if="videoFrames[peer.node_id]"
                      :src="videoFrames[peer.node_id]"
                      class="absolute inset-0 h-full w-full object-cover"
                      :alt="$t('tutoring.session.peerVideoAlt', { name: peerDisplayName(peer.node_id) })"
                    />
                    <!-- Placeholder when no video -->
                    <div v-else class="absolute inset-0 flex flex-col items-center justify-center gap-2 text-muted-foreground">
                      <div class="flex h-14 w-14 items-center justify-center rounded-full bg-muted text-xl font-bold">
                        {{ peerInitials(peer.node_id) }}
                      </div>
                      <span class="text-xs opacity-60">{{ peerDisplayName(peer.node_id) }}</span>
                    </div>
                    <!-- Peer status overlay -->
                    <div class="absolute bottom-2 start-2 flex items-center gap-1.5 rounded bg-black/60 px-2 py-1 backdrop-blur-sm">
                      <span
                        class="h-1.5 w-1.5 rounded-full"
                        :class="peer.connected ? 'bg-success' : 'bg-warning'"
                      />
                      <span class="text-[0.6rem] font-medium text-white">
                        {{ peer.connected ? peerDisplayName(peer.node_id) : $t('common.status.connecting') }}
                      </span>
                    </div>
                    <!-- Speaker VU indicator on peer card -->
                    <div v-if="peers.length === 1 && outputLevel > 0.05" class="absolute bottom-2 end-2 flex items-center gap-1 rounded bg-black/60 px-1.5 py-1 backdrop-blur-sm">
                      <svg class="h-3 w-3 text-blue-400" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M19.114 5.636a9 9 0 010 12.728M16.463 8.288a5.25 5.25 0 010 7.424M6.75 8.25l4.72-4.72a.75.75 0 011.28.53v15.88a.75.75 0 01-1.28.53l-4.72-4.72H4.51c-.88 0-1.704-.507-1.938-1.354A9.01 9.01 0 012.25 12c0-.83.112-1.633.322-2.396C2.806 8.756 3.63 8.25 4.51 8.25H6.75z" />
                      </svg>
                      <div class="flex items-end gap-[2px] h-3">
                        <div
                          v-for="i in 4"
                          :key="i"
                          class="w-[2px] rounded-[1px] transition-[height,background-color] duration-(--duration-fast)"
                          :style="{ height: outputLevel >= (i * 0.2) ? `${2 + i * 1.5}px` : '2px' }"
                          :class="[
                            outputLevel >= (i * 0.2)
                              ? (i <= 2 ? 'bg-blue-400' : i === 3 ? 'bg-warning' : 'bg-destructive')
                              : 'bg-white/20',
                          ]"
                        />
                      </div>
                    </div>
                  </div>
              </VideoGrid>

              <!-- No peers yet -->
              <div v-if="peers.length === 0" class="shrink-0 rounded-xl border border-dashed border-border/60 bg-muted/10 p-4 text-center">
                <svg class="mx-auto h-8 w-8 text-muted-foreground/30" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M18 18.72a9.094 9.094 0 003.741-.479 3 3 0 00-4.682-2.72m.94 3.198l.001.031c0 .225-.012.447-.037.666A11.944 11.944 0 0112 21c-2.17 0-4.207-.576-5.963-1.584A6.062 6.062 0 016 18.719m12 0a5.971 5.971 0 00-.941-3.197m0 0A5.995 5.995 0 0012 12.75a5.995 5.995 0 00-5.058 2.772m0 0a3 3 0 00-4.681 2.72 8.986 8.986 0 003.74.477m.94-3.197a5.971 5.971 0 00-.94 3.197M15 6.75a3 3 0 11-6 0 3 3 0 016 0zm6 3a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0zm-13.5 0a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0z" />
                </svg>
                <p class="mt-3 text-sm text-muted-foreground">{{ $t('tutoring.session.waitingPeers') }}</p>
                <p class="mt-1 text-xs text-muted-foreground/70">{{ $t('tutoring.session.shareHint') }}</p>
              </div>
            </template>
          </div>
        </div>

        <!-- Not in active session -->
        <div v-else class="flex-1 min-h-0 overflow-y-auto flex items-center justify-center px-6">
          <div class="max-w-md text-center py-10">
            <div class="flex h-16 w-16 items-center justify-center rounded-full bg-muted/30 mx-auto mb-4">
              <svg class="h-8 w-8 text-muted-foreground/50" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                <path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" />
              </svg>
            </div>
            <h3 class="text-sm font-medium text-foreground">{{ $t(sessionEnded ? 'tutoring.session.ended' : 'tutoring.session.notJoinedTitle') }}</h3>
            <p class="mt-1 text-xs text-muted-foreground">{{ $t(sessionEnded ? 'tutoring.session.endedDescription' : 'tutoring.session.notJoinedDescription') }}</p>
            <button v-if="sessionRecord?.ticket && !sessionEnded && callKind === 'tutoring'" :disabled="joining" class="mt-5 rounded-lg bg-primary px-5 py-3 text-sm font-medium text-primary-foreground disabled:opacity-50" @click="rejoin">{{ $t(joining ? 'tutoring.device.joining' : 'tutoring.join.join') }}</button>
            <button
              class="mt-4 mx-2 rounded-lg bg-primary px-4 py-2 text-sm font-medium text-primary-foreground transition-colors hover:bg-primary/90"
              @click="router.push(homeRoute)"
            >
              {{ callKind === 'tutoring' ? $t('tutoring.session.backToLobby') : $t('common.actions.back') }}
            </button>
          </div>
        </div>

        <!-- Control bar (bottom) -->
        <div v-if="isActive" class="flex items-center justify-center gap-3 border-t border-border px-4 py-3 bg-card shrink-0">
          <!-- Mic toggle with VU meter ring -->
          <div class="relative">
            <button
              class="flex h-11 w-11 items-center justify-center rounded-full border pressable"
              :class="audioEnabled
                ? 'border-border bg-muted text-foreground hover:bg-muted/80'
                : 'border-destructive/50 bg-destructive/10 text-destructive hover:bg-destructive/20'"
              :title="audioEnabled ? $t('tutoring.controls.muteMic') : $t('tutoring.controls.unmuteMic')"
              :disabled="mediaBusy"
              @click="handleToggleAudio"
            >
              <svg v-if="audioEnabled" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
              </svg>
              <svg v-else class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M12 18.75a6 6 0 006-6v-1.5m-6 7.5a6 6 0 01-6-6v-1.5m6 7.5v3.75m-3.75 0h7.5M12 15.75a3 3 0 01-3-3V4.5a3 3 0 116 0v8.25a3 3 0 01-3 3z" />
                <line x1="4" y1="4" x2="20" y2="20" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" />
              </svg>
            </button>
            <!-- Circular VU ring around mic button -->
            <svg
              v-if="audioEnabled && micLevel > 0.02"
              class="absolute inset-0 h-11 w-11 -rotate-90 pointer-events-none"
              viewBox="0 0 44 44"
            >
              <circle
                cx="22" cy="22" r="20"
                fill="none"
                :stroke="micLevel > 0.8 ? '#f97316' : '#22c55e'"
                stroke-width="2.5"
                :stroke-dasharray="`${micLevel * 125.6} 125.6`"
                stroke-linecap="round"
                class="transition-[stroke-dasharray,stroke] duration-(--duration-fast)"
              />
            </svg>
          </div>

          <!-- Camera toggle (all platforms) -->
          <button
            class="flex h-11 w-11 items-center justify-center rounded-full border pressable"
            :class="videoEnabled && !screenSharing
              ? 'border-border bg-muted text-foreground hover:bg-muted/80'
              : 'border-destructive/50 bg-destructive/10 text-destructive hover:bg-destructive/20'"
            :title="videoEnabled ? $t('tutoring.controls.cameraOff') : $t('tutoring.controls.cameraOn')"
            :disabled="mediaBusy"
            @click="handleToggleVideo"
          >
            <svg v-if="videoEnabled && !screenSharing" class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" />
            </svg>
            <svg v-else class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M15.75 10.5l4.72-4.72a.75.75 0 011.28.53v11.38a.75.75 0 01-1.28.53l-4.72-4.72M12 18.75H4.5a2.25 2.25 0 01-2.25-2.25V9m12.841 9.091L16.5 19.5m-1.409-1.409c.407-.407.659-.97.659-1.591v-9a2.25 2.25 0 00-2.25-2.25h-9c-.621 0-1.184.252-1.591.659m12.182 12.182L2.909 5.909M1.5 4.5l1.409 1.409" />
            </svg>
          </button>

          <!-- Screen share toggle (desktop only) -->
          <button
            v-if="!isMobilePlatform"
            class="flex h-11 w-11 items-center justify-center rounded-full border pressable"
            :class="screenSharing
              ? 'border-primary/50 bg-primary/10 text-primary hover:bg-primary/20'
              : 'border-border bg-muted text-foreground hover:bg-muted/80'"
            :title="screenSharing ? $t('tutoring.controls.stopShare') : $t('tutoring.controls.share')"
            :disabled="mediaBusy"
            @click="handleToggleScreenShare"
          >
            <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M9 17.25v1.007a3 3 0 01-.879 2.122L7.5 21h9l-.621-.621A3 3 0 0115 18.257V17.25m6-12V15a2.25 2.25 0 01-2.25 2.25H5.25A2.25 2.25 0 013 15V5.25m18 0A2.25 2.25 0 0018.75 3H5.25A2.25 2.25 0 003 5.25m18 0V12a9 9 0 01-9 9m9-15V12a9 9 0 01-9 9m0 0a9 9 0 01-9-9V5.25" />
            </svg>
          </button>

          <!-- Speaker output level indicator -->
          <div class="relative" v-if="outputLevel > 0.02">
            <div
              class="flex h-11 w-11 items-center justify-center rounded-full border border-border bg-muted text-foreground"
              :title="$t('tutoring.controls.speakerLevel')"
            >
              <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M19.114 5.636a9 9 0 010 12.728M16.463 8.288a5.25 5.25 0 010 7.424M6.75 8.25l4.72-4.72a.75.75 0 011.28.53v15.88a.75.75 0 01-1.28.53l-4.72-4.72H4.51c-.88 0-1.704-.507-1.938-1.354A9.01 9.01 0 012.25 12c0-.83.112-1.633.322-2.396C2.806 8.756 3.63 8.25 4.51 8.25H6.75z" />
              </svg>
            </div>
            <!-- Circular VU ring around speaker indicator -->
            <svg
              class="absolute inset-0 h-11 w-11 -rotate-90 pointer-events-none"
              viewBox="0 0 44 44"
            >
              <circle
                cx="22" cy="22" r="20"
                fill="none"
                :stroke="outputLevel > 0.8 ? '#f97316' : '#3b82f6'"
                stroke-width="2.5"
                :stroke-dasharray="`${outputLevel * 125.6} 125.6`"
                stroke-linecap="round"
                class="transition-[stroke-dasharray,stroke] duration-(--duration-fast)"
              />
            </svg>
          </div>

          <!-- Divider -->
          <div class="h-6 w-px bg-border" />

          <!-- Leave button (large, destructive) -->
          <button
            class="flex h-11 items-center gap-2 rounded-full bg-destructive px-5 text-sm font-medium text-destructive-foreground pressable hover:bg-destructive/90"
            @click="showLeaveConfirm = true"
          >
            <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M15.75 9V5.25A2.25 2.25 0 0013.5 3h-6a2.25 2.25 0 00-2.25 2.25v13.5A2.25 2.25 0 007.5 21h6a2.25 2.25 0 002.25-2.25V15M12 9l-3 3m0 0l3 3m-3-3h12.75" />
            </svg>
            {{ $t('tutoring.controls.leave') }}
          </button>
        </div>
      </div>

      <!-- Chat sidebar (full overlay on mobile, side panel on desktop) -->
      <!-- Backdrop (mobile only) -->
      <Transition
        enter-active-class="transition-opacity duration-(--duration-fast) ease-out"
        enter-from-class="opacity-0"
        enter-to-class="opacity-100"
        leave-active-class="transition-opacity duration-(--duration-fast) ease-in"
        leave-from-class="opacity-100"
        leave-to-class="opacity-0"
      >
        <div
          v-if="showChat && isActive"
          class="absolute inset-0 z-20 bg-black/40 sm:hidden"
          @click="showChat = false"
        />
      </Transition>

      <Transition
        enter-active-class="transition-all duration-(--duration-base) ease-out"
        enter-from-class="translate-x-full sm:translate-x-0 sm:w-0 opacity-0"
        enter-to-class="translate-x-0 sm:w-72 opacity-100"
        leave-active-class="transition-all duration-(--duration-fast) ease-in"
        leave-from-class="translate-x-0 sm:w-72 opacity-100"
        leave-to-class="translate-x-full sm:translate-x-0 sm:w-0 opacity-0"
      >
        <div v-if="showChat && isActive" class="absolute end-0 top-0 bottom-0 z-30 sm:relative sm:inset-auto sm:z-auto flex w-[min(20rem,85vw)] sm:w-72 flex-col border-s border-border bg-card shrink-0 overflow-hidden shadow-xl sm:shadow-none">
          <!-- Chat header -->
          <div class="flex items-center justify-between border-b border-border px-4 py-3 shrink-0">
            <h3 class="text-sm font-semibold text-foreground">{{ $t('tutoring.chat.title') }}</h3>
            <button
              class="rounded p-1 text-muted-foreground hover:bg-muted hover:text-foreground pressable"
              @click="showChat = false"
            >
              <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
              </svg>
            </button>
          </div>

          <!-- Messages -->
          <div ref="chatScrollRef" class="flex-1 overflow-y-auto p-3 space-y-3">
            <div v-if="chatMessages.length === 0" class="flex flex-col items-center justify-center h-full text-center py-8">
              <svg class="h-8 w-8 text-muted-foreground/20 mb-2" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                <path stroke-linecap="round" stroke-linejoin="round" d="M8.625 9.75a.375.375 0 11-.75 0 .375.375 0 01.75 0zm0 0H8.25m4.125 0a.375.375 0 11-.75 0 .375.375 0 01.75 0zm0 0H12m4.125 0a.375.375 0 11-.75 0 .375.375 0 01.75 0zm0 0h-.375m-13.5 3.01c0 1.6 1.123 2.994 2.707 3.227 1.087.16 2.185.283 3.293.369V21l4.184-4.183a1.14 1.14 0 01.778-.332 48.294 48.294 0 005.83-.498c1.585-.233 2.708-1.626 2.708-3.228V6.741c0-1.602-1.123-2.995-2.707-3.228A48.394 48.394 0 0012 3c-2.392 0-4.744.175-7.043.513C3.373 3.746 2.25 5.14 2.25 6.741v6.018z" />
              </svg>
              <p class="text-xs text-muted-foreground">{{ $t('tutoring.chat.empty') }}</p>
              <p class="text-[0.65rem] text-muted-foreground/60 mt-0.5">{{ $t('tutoring.chat.p2pHint') }}</p>
            </div>

            <!-- A new message rises in (full motion only); input and scroll never wait. -->
            <TransitionGroup name="motion-rise">
            <div
              v-for="(msg, i) in chatMessages"
              :key="i"
              data-call-message
              class="group"
            >
              <div
                class="rounded-lg px-3 py-2 text-sm"
                :class="msg.sender === 'self'
                  ? 'bg-primary/10 ms-6'
                  : 'bg-muted me-6'"
              >
                <div class="flex items-center gap-2 mb-0.5">
                  <span class="text-[0.65rem] font-semibold" :class="msg.sender === 'self' ? 'text-primary' : 'text-foreground'">
                    {{ msg.sender === 'self' ? $t('tutoring.session.you') : (msg.sender_name || peerDisplayName(msg.sender)) }}
                  </span>
                  <span class="text-[0.6rem] text-muted-foreground/60">
                    {{ formatChatTime(msg.timestamp) }}
                  </span>
                </div>
                <p class="text-xs text-foreground/90 whitespace-pre-wrap break-words">{{ msg.text }}</p>
              </div>
            </div>
            </TransitionGroup>
          </div>

          <!-- Chat input -->
          <div class="border-t border-border p-3 shrink-0">
            <div class="flex gap-2">
              <input
                v-model="chatInput"
                type="text"
                :placeholder="$t('tutoring.chat.placeholder')"
                maxlength="2000"
                class="flex-1 rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground placeholder-muted-foreground focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary"
                @keydown.enter="handleSendChat"
              />
              <button
                class="flex h-9 w-9 items-center justify-center rounded-lg bg-primary text-primary-foreground pressable hover:bg-primary/90 disabled:opacity-40"
                :disabled="!chatInput.trim()"
                @click="handleSendChat"
              >
                <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M6 12L3.269 3.126A59.768 59.768 0 0121.485 12 59.77 59.77 0 013.27 20.876L5.999 12zm0 0h7.5" />
                </svg>
              </button>
            </div>
          </div>
        </div>
      </Transition>
    </div>

    <!-- Error bar (dismissible) -->
    <div
      v-if="lastError && !dismissedError"
      class="shrink-0 border-t border-destructive/30 bg-destructive/5 px-4 py-2 flex items-center gap-2"
    >
      <span class="flex-1 text-xs text-destructive">{{ lastError }}</span>
      <button
        class="rounded p-0.5 text-destructive/60 hover:text-destructive hover:bg-destructive/10 transition-colors"
        @click="dismissedError = true"
        :title="$t('tutoring.session.dismiss')"
      >
        <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
          <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
        </svg>
      </button>
    </div>

    <Teleport to="body">
      <div
        v-if="showCallDevices"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm"
        @click.self="showCallDevices = false"
      >
        <div class="mx-4 w-full max-w-md rounded-xl border border-border bg-card p-6 shadow-xl">
          <h2 class="mb-4 text-lg font-semibold text-foreground">{{ $t('tutoring.device.devices') }}</h2>
          <CallDevicePicker
            in-call
            :model-value="deviceChoice"
            :devices="callDevices.devices.value"
            :disabled="mediaBusy"
            @update:model-value="value => Object.assign(deviceChoice, value)"
            @camera-change="camera => setCamera(camera).catch(() => undefined)"
          />
          <div class="mt-5 flex justify-end">
            <button class="rounded-lg border border-border px-3 py-1.5 text-sm text-foreground hover:bg-muted" @click="showCallDevices = false">
              {{ $t('tutoring.session.dismiss') }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>

    <Teleport to="body">
      <Transition
        enter-active-class="transition-all duration-(--duration-base)"
        enter-from-class="opacity-0"
        enter-to-class="opacity-100"
        leave-active-class="transition-all duration-(--duration-fast)"
        leave-from-class="opacity-100"
        leave-to-class="opacity-0"
      >
        <div
          v-if="showAudioDevices && isIOS"
          class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm"
          @click.self="showAudioDevices = false"
        >
          <div class="w-full max-w-md rounded-xl border border-border bg-card p-6 shadow-xl mx-4">
            <h2 class="text-lg font-semibold text-foreground">{{ $t('tutoring.audio.title') }}</h2>
            <p class="mt-1 text-sm text-muted-foreground">
              {{ $t('tutoring.audio.subtitle') }}
            </p>

            <div v-if="loadingAudioDevices" class="mt-4 rounded-lg border border-border bg-muted/30 px-3 py-4 text-sm text-muted-foreground">
              {{ $t('tutoring.audio.loading') }}
            </div>

            <div v-else class="mt-4 space-y-4">
              <div>
                <label class="text-sm font-medium text-foreground" for="session-audio-output">{{ $t('tutoring.audio.output') }}</label>
                <select
                  id="session-audio-output"
                  v-model="selectedAudioOutput"
                  class="mt-1 w-full rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary"
                >
                  <option
                    v-for="device in availableDevices?.audio_outputs ?? []"
                    :key="device.id"
                    :value="device.id"
                  >
                    {{ device.name || device.id }}{{ device.is_default ? $t('tutoring.audio.currentSuffix') : '' }}
                  </option>
                </select>
              </div>

              <div>
                <label class="text-sm font-medium text-foreground" for="session-audio-input">{{ $t('tutoring.device.microphone') }}</label>
                <select
                  id="session-audio-input"
                  v-model="selectedMicInput"
                  class="mt-1 w-full rounded-lg border border-border bg-background px-3 py-2 text-sm text-foreground focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary"
                >
                  <option
                    v-for="device in availableDevices?.audio_inputs ?? []"
                    :key="device.id"
                    :value="device.id"
                  >
                    {{ device.name || device.id }}{{ device.is_default ? $t('tutoring.audio.currentSuffix') : '' }}
                  </option>
                </select>
              </div>

              <p class="text-xs text-muted-foreground">
                {{ $t('tutoring.audio.iosHint') }}
              </p>
            </div>

            <div class="mt-6 flex justify-end gap-2">
              <button
                class="rounded-lg border border-border px-4 py-2 text-sm font-medium text-foreground transition-colors hover:bg-muted"
                @click="showAudioDevices = false"
              >
                {{ $t('common.actions.cancel') }}
              </button>
              <button
                class="rounded-lg bg-primary px-4 py-2 text-sm font-medium text-primary-foreground transition-colors hover:bg-primary/90 disabled:opacity-50"
                :disabled="loadingAudioDevices || applyingAudioDevices"
                @click="applyAudioDevices"
              >
                {{ applyingAudioDevices ? $t('tutoring.audio.applying') : $t('tutoring.audio.apply') }}
              </button>
            </div>
          </div>
        </div>
      </Transition>
    </Teleport>

    <!-- Leave confirmation modal -->
    <Teleport to="body">
      <Transition
        enter-active-class="transition-all duration-(--duration-base)"
        enter-from-class="opacity-0"
        enter-to-class="opacity-100"
        leave-active-class="transition-all duration-(--duration-fast)"
        leave-from-class="opacity-100"
        leave-to-class="opacity-0"
      >
        <div v-if="showLeaveConfirm" class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm" @click.self="showLeaveConfirm = false">
          <div class="w-full max-w-sm rounded-xl border border-border bg-card p-6 shadow-xl mx-4">
            <h2 class="text-lg font-semibold text-foreground">{{ $t('tutoring.leave.title') }}</h2>
            <p class="mt-2 text-sm text-muted-foreground">{{ $t('tutoring.leave.desc') }}</p>
            <div class="mt-6 flex justify-end gap-2">
              <button
                class="rounded-lg border border-border px-4 py-2 text-sm font-medium text-foreground transition-colors hover:bg-muted"
                @click="showLeaveConfirm = false"
              >
                {{ $t('tutoring.leave.stay') }}
              </button>
              <button
                class="rounded-lg bg-destructive px-4 py-2 text-sm font-medium text-destructive-foreground transition-colors hover:bg-destructive/90"
                @click="handleLeave"
              >
                {{ $t('tutoring.leave.confirm') }}
              </button>
            </div>
          </div>
        </div>
      </Transition>
    </Teleport>

    <!-- Ticket fallback modal (when clipboard API fails) -->
    <Teleport to="body">
      <Transition
        enter-active-class="transition-all duration-(--duration-base)"
        enter-from-class="opacity-0"
        enter-to-class="opacity-100"
        leave-active-class="transition-all duration-(--duration-fast)"
        leave-from-class="opacity-100"
        leave-to-class="opacity-0"
      >
        <div v-if="showTicketFallback" class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm" @click.self="showTicketFallback = false">
          <div class="w-full max-w-md rounded-xl border border-border bg-card p-6 shadow-xl mx-4">
            <h2 class="text-lg font-semibold text-foreground">{{ $t('tutoring.ticketFallback.title') }}</h2>
            <p class="mt-1 text-sm text-muted-foreground">{{ $t('tutoring.ticketFallback.desc') }}</p>
            <textarea
              readonly
              :value="sessionStatus?.ticket ?? ''"
              rows="4"
              class="mt-3 w-full rounded-lg border border-border bg-muted px-3 py-2 text-sm font-mono text-foreground select-all focus:outline-none"
              @focus="($event.target as HTMLTextAreaElement).select()"
            />
            <div class="mt-4 flex justify-end">
              <button
                class="rounded-lg bg-primary px-4 py-2 text-sm font-medium text-primary-foreground transition-colors hover:bg-primary/90"
                @click="showTicketFallback = false"
              >
                {{ $t('common.actions.done') }}
              </button>
            </div>
          </div>
        </div>
      </Transition>
    </Teleport>

    <!-- QR invite modal -->
    <Teleport to="body">
      <Transition
        enter-active-class="transition-all duration-(--duration-base)"
        enter-from-class="opacity-0"
        enter-to-class="opacity-100"
        leave-active-class="transition-all duration-(--duration-fast)"
        leave-from-class="opacity-100"
        leave-to-class="opacity-0"
      >
        <div v-if="showQrInvite && sessionStatus?.ticket && offersInvites" class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 backdrop-blur-sm" @click.self="showQrInvite = false">
          <div class="w-full max-w-sm rounded-xl border border-border bg-card p-6 shadow-xl mx-4">
            <h2 class="text-lg font-semibold text-foreground">{{ $t('tutoring.qrInvite.title') }}</h2>
            <p class="mt-1 text-sm text-muted-foreground">{{ $t('tutoring.qrInvite.desc') }}</p>
            <div class="mt-4 flex justify-center">
              <QrCodeDisplay :value="sessionStatus.ticket" :size="260" />
            </div>
            <div class="mt-4 flex justify-end gap-2">
              <button
                class="rounded-lg border border-border px-3 py-1.5 text-sm font-medium text-foreground transition-colors hover:bg-muted"
                @click="copyTicket"
              >
                {{ ticketCopied ? $t('common.actions.copied') : $t('tutoring.qrInvite.copy') }}
              </button>
              <button
                class="rounded-lg bg-primary px-4 py-1.5 text-sm font-medium text-primary-foreground transition-colors hover:bg-primary/90"
                @click="showQrInvite = false"
              >
                {{ $t('common.actions.done') }}
              </button>
            </div>
          </div>
        </div>
      </Transition>
    </Teleport>

    <LiveDiagnosticsModal
      :open="showDiagnostics"
      :diagnostics="diagnosticsData"
      @close="showDiagnostics = false"
      @refresh="handleShowDiagnostics"
    />

    <Teleport to="body">
      <div v-if="showCaptionConsent" class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4 backdrop-blur-sm" @click.self="showCaptionConsent = false">
        <div class="card w-full max-w-md p-6">
          <h2 class="text-lg font-semibold text-foreground">{{ $t('tutoring.captions.title') }}</h2>
          <p class="mt-2 text-sm leading-relaxed text-muted-foreground">{{ isInterviewCall ? $t('tutoring.captions.descriptionInterview') : $t('tutoring.captions.description') }}</p>
          <p v-if="!speech.locallyAvailable.value" class="mt-4 rounded-lg border border-warning/30 bg-warning/10 p-3 text-xs text-warning-text">{{ $t('tutoring.captions.unavailable') }}</p>
          <p v-if="speech.error.value" class="mt-2 text-xs text-destructive">{{ speech.error.value }}</p>
          <div class="mt-6 flex justify-end gap-2">
            <button class="btn btn-outline" @click="showCaptionConsent = false">{{ $t('tutoring.captions.cancel') }}</button>
            <button class="btn btn-primary" :disabled="!speech.locallyAvailable.value" @click="enableSharedCaptions">{{ $t('tutoring.captions.enable') }}</button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
