import { computed, ref, readonly } from 'vue'
import type {
  TutoringSessionInfo,
  CallKind,
  TutoringSessionStatus,
  TutoringPeer,
  TutoringVideoFrame,
  TutoringChatMessage,
  TutoringTranscriptMessage,
  DeviceCheckResult,
  DeviceList,
  AudioLevelEvent,
} from '@/types'
import { useLocalApi } from './useLocalApi'
import { onProfileLocked } from './useProfiles'
import { errorMessage } from '@/utils/errorMessage'

const { invoke } = useLocalApi()

// ── Module-level singleton state ───────────────────────────────────

const sessionStatus = ref<TutoringSessionStatus | null>(null)
const sessions = ref<TutoringSessionInfo[]>([])
const lastError = ref<string | null>(null)
const loading = ref(false)

/** Map of node_id → latest JPEG data URL for rendering video frames. */
const videoFrames = ref<Record<string, string>>({})
const mediaBusy = ref(false)

/** Chat message history for the current session. */
const chatMessages = ref<TutoringChatMessage[]>([])

/** Participant-controlled on-device transcript segments shared in the room. */
const transcriptMessages = ref<TutoringTranscriptMessage[]>([])

/** Map of node_id → display name (learned via gossip /names topic). */
const peerNames = ref<Record<string, string>>({})

/** Number of chat messages received while the chat panel was closed. */
const unreadChatCount = ref(0)

/** Whether the chat panel is currently visible (set by the session page). */
const chatOpen = ref(false)

/** Current mic input level (0.0–1.0) for the VU meter. Updated ~20x/s via Tauri events. */
const micLevel = ref(0)

/** Current output level (0.0–1.0) from remote audio playback. Updated ~20x/s via Tauri events. */
const outputLevel = ref(0)

let pollInterval: ReturnType<typeof setInterval> | null = null
let pollSubscribers = 0

// ── Tauri event listeners (set up once globally) ───────────────────

let videoUnlisten: (() => void) | null = null
let chatUnlisten: (() => void) | null = null
let transcriptUnlisten: (() => void) | null = null
let peerEndedUnlisten: (() => void) | null = null
let peerNameUnlisten: (() => void) | null = null
let participantAudioUnlisten: (() => void) | null = null
let audioLevelUnlisten: (() => void) | null = null
let listenerSetup: Promise<void> | null = null
let profileGeneration = 0

function isCurrentProfile(generation: number): boolean {
  return generation === profileGeneration
}

/** Pending video frames batched via rAF to avoid overwhelming Vue reactivity. */
const pendingFrames: Record<string, string> = {}
let rafId: number | null = null

/**
 * Frames waiting to be decoded, newest only, per tile.
 *
 * An <img> handed a JPEG it has not decoded yet can paint nothing until it
 * has, so a tile flashed blank between frames. Each frame is decoded
 * off-screen first and only then shown; a tile that decodes slower than
 * frames arrive skips to the newest. Bumping a tile's epoch (its video ended)
 * or `frameEpoch` (teardown) drops whatever is still in flight.
 */
const decodeQueue: Record<string, string> = {}
const decoding = new Set<string>()
const tileEpochs: Record<string, number> = {}
let frameEpoch = 0

function queueVideoFrame(nodeId: string, src: string) {
  decodeQueue[nodeId] = src
  if (decoding.has(nodeId)) return
  decoding.add(nodeId)
  void decodeFrames(nodeId, frameEpoch, tileEpochs[nodeId] ?? 0)
}

async function decodeFrames(nodeId: string, epoch: number, tileEpoch: number) {
  const current = () => epoch === frameEpoch && tileEpoch === (tileEpochs[nodeId] ?? 0)
  while (current() && decodeQueue[nodeId] !== undefined) {
    const src = decodeQueue[nodeId]!
    delete decodeQueue[nodeId]
    const still = new Image()
    still.src = src
    try {
      await still.decode()
    } catch {
      continue
    }
    if (!current()) break
    pendingFrames[nodeId] = src
    if (rafId === null) {
      rafId = requestAnimationFrame(flushVideoFrames)
    }
  }
  if (epoch === frameEpoch) decoding.delete(nodeId)
}

function dropVideoTile(nodeId: string) {
  tileEpochs[nodeId] = (tileEpochs[nodeId] ?? 0) + 1
  decoding.delete(nodeId)
  delete decodeQueue[nodeId]
  delete pendingFrames[nodeId]
}

function flushVideoFrames() {
  rafId = null
  const keys = Object.keys(pendingFrames)
  if (keys.length === 0) return
  const updated = { ...videoFrames.value }
  for (const key of keys) {
    updated[key] = pendingFrames[key]!
    delete pendingFrames[key]
  }
  videoFrames.value = updated
}

async function setupEventListeners() {
  if (
    videoUnlisten
    && chatUnlisten
    && transcriptUnlisten
    && peerEndedUnlisten
    && peerNameUnlisten
    && participantAudioUnlisten
    && audioLevelUnlisten
  ) return
  if (listenerSetup) return listenerSetup

  const generation = profileGeneration
  const setup = (async () => {
    const installed: Array<() => void> = []
    const { listen } = await import('@tauri-apps/api/event')
    if (!isCurrentProfile(generation)) return

    try {
      const nextVideoUnlisten = await listen<TutoringVideoFrame>('tutoring:video-frame', (event) => {
        if (!isCurrentProfile(generation)) return
        const { node_id, jpeg_b64 } = event.payload
        queueVideoFrame(node_id, `data:image/jpeg;base64,${jpeg_b64}`)
      })
      installed.push(nextVideoUnlisten)
      if (!isCurrentProfile(generation)) return

      const nextChatUnlisten = await listen<TutoringChatMessage>('tutoring:chat', (event) => {
        if (!isCurrentProfile(generation)) return
        chatMessages.value = [...chatMessages.value, event.payload]
        if (!chatOpen.value) {
          unreadChatCount.value++
        }
      })
      installed.push(nextChatUnlisten)
      if (!isCurrentProfile(generation)) return

      const nextTranscriptUnlisten = await listen<TutoringTranscriptMessage>(
        'tutoring:transcript',
        (event) => {
          if (!isCurrentProfile(generation)) return
          transcriptMessages.value = [...transcriptMessages.value, event.payload].slice(-200)
        },
      )
      installed.push(nextTranscriptUnlisten)
      if (!isCurrentProfile(generation)) return

      const nextPeerEndedUnlisten = await listen<{ node_id: string }>(
        'tutoring:peer-video-ended',
        (event) => {
          if (!isCurrentProfile(generation)) return
          const { node_id } = event.payload
          dropVideoTile(node_id)
          const updated = { ...videoFrames.value }
          delete updated[node_id]
          videoFrames.value = updated
        },
      )
      installed.push(nextPeerEndedUnlisten)
      if (!isCurrentProfile(generation)) return

      const nextPeerNameUnlisten = await listen<{ node_id: string; display_name: string }>(
        'tutoring:peer-name',
        (event) => {
          if (!isCurrentProfile(generation)) return
          const { node_id, display_name } = event.payload
          peerNames.value = {
            ...peerNames.value,
            [node_id]: display_name,
          }
        },
      )
      installed.push(nextPeerNameUnlisten)
      if (!isCurrentProfile(generation)) return

      const nextParticipantAudio = await listen<{ session_id: string, node_id: string, mic_on: boolean, speaking: boolean }>(
        'tutoring:participant-audio',
        ({ payload }) => {
          const status = sessionStatus.value
          if (!isCurrentProfile(generation) || !status || status.session_id !== payload.session_id) return
          if (payload.node_id === 'self') {
            status.self_speaking = payload.speaking
            status.audio_enabled = payload.mic_on
          } else {
            const peer = status.peers.find(item => item.node_id === payload.node_id)
            if (peer) {
              peer.mic_on = payload.mic_on
              peer.speaking = payload.speaking
            }
          }
        },
      )
      installed.push(nextParticipantAudio)
      if (!isCurrentProfile(generation)) return

      const nextAudioLevelUnlisten = await listen<AudioLevelEvent>(
        'tutoring:audio-level',
        (event) => {
          if (!isCurrentProfile(generation)) return
          micLevel.value = event.payload.mic_level
          outputLevel.value = event.payload.output_level
        },
      )
      installed.push(nextAudioLevelUnlisten)
      if (!isCurrentProfile(generation)) return

      videoUnlisten = nextVideoUnlisten
      chatUnlisten = nextChatUnlisten
      transcriptUnlisten = nextTranscriptUnlisten
      peerEndedUnlisten = nextPeerEndedUnlisten
      peerNameUnlisten = nextPeerNameUnlisten
      participantAudioUnlisten = nextParticipantAudio
      audioLevelUnlisten = nextAudioLevelUnlisten
      installed.length = 0
    } finally {
      for (const unlisten of installed) unlisten()
    }
  })()
  listenerSetup = setup
  try {
    await setup
  } catch (e) {
    console.warn('Failed to set up Tauri event listeners:', e)
  } finally {
    if (listenerSetup === setup) listenerSetup = null
  }
}

function teardownEventListeners() {
  if (videoUnlisten) {
    videoUnlisten()
    videoUnlisten = null
  }
  if (chatUnlisten) {
    chatUnlisten()
    chatUnlisten = null
  }
  if (transcriptUnlisten) {
    transcriptUnlisten()
    transcriptUnlisten = null
  }
  if (peerEndedUnlisten) {
    peerEndedUnlisten()
    peerEndedUnlisten = null
  }
  if (peerNameUnlisten) {
    peerNameUnlisten()
    peerNameUnlisten = null
  }
  participantAudioUnlisten?.()
  participantAudioUnlisten = null
  if (audioLevelUnlisten) {
    audioLevelUnlisten()
    audioLevelUnlisten = null
  }
  if (rafId !== null) {
    cancelAnimationFrame(rafId)
    rafId = null
  }
  for (const key of Object.keys(pendingFrames)) {
    delete pendingFrames[key]
  }
  frameEpoch++
  decoding.clear()
  for (const key of Object.keys(decodeQueue)) {
    delete decodeQueue[key]
  }
  micLevel.value = 0
  outputLevel.value = 0
}

function resetForProfileLock(): void {
  profileGeneration++
  listenerSetup = null
  if (pollInterval) clearInterval(pollInterval)
  pollInterval = null
  pollSubscribers = 0
  sessionStatus.value = null
  sessions.value = []
  lastError.value = null
  loading.value = false
  videoFrames.value = {}
  chatMessages.value = []
  transcriptMessages.value = []
  peerNames.value = {}
  unreadChatCount.value = 0
  chatOpen.value = false
  teardownEventListeners()
}

onProfileLocked(resetForProfileLock)

// ── API functions ──────────────────────────────────────────────────

async function refreshStatus(): Promise<void> {
  const generation = profileGeneration
  try {
    const status = await invoke<TutoringSessionStatus | null>('tutoring_status')
    if (isCurrentProfile(generation)) {
      sessionStatus.value = status
      lastError.value = null
    }
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) {
      lastError.value = errorMessage(e)
    }
  }
}

async function refreshSessions(): Promise<void> {
  const generation = profileGeneration
  try {
    const loaded = await invoke<TutoringSessionInfo[]>('tutoring_list_sessions')
    if (isCurrentProfile(generation)) sessions.value = loaded
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) {
      lastError.value = errorMessage(e)
    }
  }
}

/** What a call is for, recorded with it when it is created or joined. */
export interface CallContext {
  media?: { camera: boolean; microphone: boolean }
  kind?: CallKind
  /** The classroom, interview or plugin element it belongs to. */
  contextId?: string | null
}

async function createRoom(
  title: string,
  displayName?: string,
  cameraId?: string | null,
  micId?: string | null,
  speakerId?: string | null,
  call: CallContext = {},
): Promise<TutoringSessionInfo> {
  const generation = profileGeneration
  loading.value = true
  lastError.value = null
  try {
    const session = await invoke<TutoringSessionInfo>('tutoring_create_room', {
      title,
      displayName: displayName || null,
      cameraId: cameraId || null,
      micId: micId || null,
      speakerId: speakerId || null,
      ...(call.media && { media: call.media }),
      kind: call.kind ?? 'tutoring',
      contextId: call.contextId ?? null,
    })
    if (!isCurrentProfile(generation)) throw new Error('Profile changed while creating room')
    await setupEventListeners()
    if (!isCurrentProfile(generation)) throw new Error('Profile changed while creating room')
    chatMessages.value = []
    transcriptMessages.value = []
    videoFrames.value = {}
    peerNames.value = {}
    unreadChatCount.value = 0
    await refreshStatus()
    await refreshSessions()
    return session
  } catch (e: unknown) {
    const msg = errorMessage(e)
    if (isCurrentProfile(generation)) lastError.value = msg
    throw new Error(msg)
  } finally {
    if (isCurrentProfile(generation)) loading.value = false
  }
}

async function joinRoom(
  ticket: string,
  title?: string,
  displayName?: string,
  cameraId?: string | null,
  micId?: string | null,
  speakerId?: string | null,
  call: CallContext = {},
): Promise<TutoringSessionInfo> {
  const generation = profileGeneration
  loading.value = true
  lastError.value = null
  try {
    const session = await invoke<TutoringSessionInfo>('tutoring_join_room', {
      ticket,
      title: title || null,
      displayName: displayName || null,
      cameraId: cameraId || null,
      micId: micId || null,
      speakerId: speakerId || null,
      ...(call.media && { media: call.media }),
      kind: call.kind ?? 'tutoring',
      contextId: call.contextId ?? null,
    })
    if (!isCurrentProfile(generation)) throw new Error('Profile changed while joining room')
    await setupEventListeners()
    if (!isCurrentProfile(generation)) throw new Error('Profile changed while joining room')
    chatMessages.value = []
    transcriptMessages.value = []
    videoFrames.value = {}
    peerNames.value = {}
    unreadChatCount.value = 0
    await refreshStatus()
    await refreshSessions()
    return session
  } catch (e: unknown) {
    const msg = errorMessage(e)
    if (isCurrentProfile(generation)) lastError.value = msg
    throw new Error(msg)
  } finally {
    if (isCurrentProfile(generation)) loading.value = false
  }
}

async function leaveRoom(): Promise<void> {
  const generation = profileGeneration
  loading.value = true
  lastError.value = null
  try {
    await invoke('tutoring_leave_room')
    if (!isCurrentProfile(generation)) return
    sessionStatus.value = null
    videoFrames.value = {}
    chatMessages.value = []
    transcriptMessages.value = []
    peerNames.value = {}
    unreadChatCount.value = 0
    teardownEventListeners()
    await refreshSessions()
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) {
      lastError.value = errorMessage(e)
    }
  } finally {
    if (isCurrentProfile(generation)) loading.value = false
  }
}

/**
 * Run one change to this device's camera, microphone or screen share.
 *
 * One at a time: each toggle asks for the opposite of what the last status
 * showed, so a second click before that status catches up would undo the
 * first (and swapping cameras takes a moment). While one runs, `mediaBusy` is
 * true and further changes are ignored.
 */
async function changeMedia<T>(change: () => Promise<T>, current: () => T): Promise<T> {
  if (mediaBusy.value) return current()
  const generation = profileGeneration
  mediaBusy.value = true
  try {
    const result = await change()
    if (isCurrentProfile(generation)) await refreshStatus()
    return result
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) lastError.value = errorMessage(e)
    throw e
  } finally {
    mediaBusy.value = false
  }
}

function toggleVideo(enable: boolean): Promise<boolean> {
  return changeMedia(() => invoke<boolean>('tutoring_toggle_video', { enable }), () => sessionStatus.value?.video_enabled ?? false)
}

/** Forget the last error, once a caller has handled it. */
function clearError() {
  lastError.value = null
}

function toggleAudio(enable: boolean): Promise<boolean> {
  return changeMedia(() => invoke<boolean>('tutoring_toggle_audio', { enable }), () => sessionStatus.value?.audio_enabled ?? false)
}

function toggleScreenShare(enable: boolean): Promise<boolean> {
  return changeMedia(() => invoke<boolean>('tutoring_toggle_screen_share', { enable }), () => sessionStatus.value?.screen_sharing ?? false)
}

/** Use another camera for the rest of the call. Returns the camera in use. */
function setCamera(cameraId: string | null): Promise<string | null> {
  return changeMedia(() => invoke<string | null>('tutoring_set_camera', { cameraId }), () => sessionStatus.value?.camera_name ?? null)
}

async function sendChat(text: string): Promise<void> {
  const generation = profileGeneration
  try {
    await invoke('tutoring_send_chat', { text })
    if (!isCurrentProfile(generation)) return
    // Add our own message to the local list (server doesn't echo it back)
    chatMessages.value = [
      ...chatMessages.value,
      {
        sender: 'self',
        sender_name: null,
        text,
        timestamp: Date.now(),
      },
    ]
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) lastError.value = errorMessage(e)
    throw e
  }
}

async function sendTranscript(text: string, confidence?: number): Promise<void> {
  const generation = profileGeneration
  try {
    await invoke('tutoring_send_transcript', { text, confidence })
    if (!isCurrentProfile(generation)) return
    transcriptMessages.value = [
      ...transcriptMessages.value,
      {
        sender: 'self',
        sender_name: null,
        text,
        confidence: confidence ?? null,
        timestamp: Date.now(),
      },
    ].slice(-200)
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) lastError.value = errorMessage(e)
    throw e
  }
}

async function getPeers(): Promise<TutoringPeer[]> {
  const generation = profileGeneration
  try {
    const peers = await invoke<TutoringPeer[]>('tutoring_peers')
    return isCurrentProfile(generation) ? peers : []
  } catch {
    return []
  }
}

/** Get diagnostic info about the current A/V pipeline state. */
async function getDiagnostics(): Promise<Record<string, unknown> | null> {
  const generation = profileGeneration
  try {
    const diagnostics = await invoke<Record<string, unknown> | null>('tutoring_diagnostics')
    return isCurrentProfile(generation) ? diagnostics : null
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) console.warn('Failed to get diagnostics:', e)
    return null
  }
}

function emptyDeviceList(): DeviceList {
  return {
    audio_inputs: [],
    audio_outputs: [],
    cameras: [],
    selected_audio_input: null,
    selected_audio_output: null,
  }
}

/** List all available audio and camera devices. */
async function listDevices(): Promise<DeviceList> {
  const generation = profileGeneration
  try {
    const devices = await invoke<DeviceList>('tutoring_list_devices')
    return isCurrentProfile(generation) ? devices : emptyDeviceList()
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) console.warn('Failed to list devices:', e)
    return emptyDeviceList()
  }
}

async function setAudioDevices(micId?: string | null, speakerId?: string | null): Promise<void> {
  const generation = profileGeneration
  try {
    await invoke('tutoring_set_audio_devices', {
      micId: micId || null,
      speakerId: speakerId || null,
    })
    if (isCurrentProfile(generation)) await refreshStatus()
  } catch (e: unknown) {
    if (isCurrentProfile(generation)) lastError.value = errorMessage(e)
    throw e
  }
}

/** Check device availability (camera + mic) before joining a session. */
async function checkDevices(): Promise<DeviceCheckResult> {
  const generation = profileGeneration
  try {
    const result = await invoke<DeviceCheckResult>('tutoring_check_devices')
    return isCurrentProfile(generation)
      ? result
      : {
          has_camera: false,
          camera_name: null,
          has_audio: false,
          error: 'Profile changed while checking devices',
        }
  } catch (e: unknown) {
    return {
      has_camera: false,
      camera_name: null,
      has_audio: false,
      error: errorMessage(e),
    }
  }
}

function startPolling(intervalMs = 3000) {
  pollSubscribers += 1
  if (pollInterval) return
  const refresh = () => { void refreshStatus(); void refreshSessions() }
  refresh()
  pollInterval = setInterval(refresh, intervalMs)
}

function stopPolling() {
  if (pollSubscribers > 0) {
    pollSubscribers -= 1
  }
  if (pollSubscribers === 0 && pollInterval) {
    clearInterval(pollInterval)
    pollInterval = null
  }
}

/** Set the chat panel open state (controls unread counter). */
function setChatOpen(open: boolean) {
  chatOpen.value = open
  if (open) {
    unreadChatCount.value = 0
  }
}

export function useTutoringRoom() {
  return {
    sessionStatus: readonly(sessionStatus),
    sessions: readonly(sessions),
    /** Only standalone tutoring sessions, for the tutoring lobby and sidebar. */
    tutoringSessions: computed(() => sessions.value.filter(s => (s.kind ?? 'tutoring') === 'tutoring')),
    lastError: readonly(lastError),
    loading: readonly(loading),
    videoFrames: readonly(videoFrames),
    chatMessages: readonly(chatMessages),
    transcriptMessages: readonly(transcriptMessages),
    peerNames: readonly(peerNames),
    unreadChatCount: readonly(unreadChatCount),
    micLevel: readonly(micLevel),
    outputLevel: readonly(outputLevel),
    refreshStatus,
    refreshSessions,
    createRoom,
    joinRoom,
    leaveRoom,
    clearError,
    setCamera,
    mediaBusy: readonly(mediaBusy),
    toggleVideo,
    toggleAudio,
    toggleScreenShare,
    sendChat,
    sendTranscript,
    getPeers,
    checkDevices,
    listDevices,
    setAudioDevices,
    getDiagnostics,
    startPolling,
    stopPolling,
    setupEventListeners,
    teardownEventListeners,
    setChatOpen,
  }
}
