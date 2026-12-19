import { ref, readonly } from 'vue'
import type {
  Classroom,
  ClassroomChannel,
  ClassroomMember,
  ClassroomMessage,
  JoinRequest,
  ClassroomCall,
  ClassroomJoin,
  ClassroomMessageEvent,
  ClassroomMetaEvent,
} from '@/types'
import { useLocalApi } from './useLocalApi'
import { onProfileLocked } from './useProfiles'

const { invoke } = useLocalApi()

// ── Module-level singleton state ───────────────────────────────────

const classrooms = ref<Classroom[]>([])
const currentClassroom = ref<Classroom | null>(null)
const channels = ref<ClassroomChannel[]>([])
const members = ref<ClassroomMember[]>([])

/** Map of channelId → message array (newest last). */
const messages = ref<Record<string, ClassroomMessage[]>>({})

const joinRequests = ref<JoinRequest[]>([])
/** This device's own requests to join classrooms, until they are answered. */
const joins = ref<ClassroomJoin[]>([])
/** The classroom this device was just removed from while it was open. */
const removedClassroomId = ref<string | null>(null)
const activeCall = ref<ClassroomCall | null>(null)
const loading = ref(false)
const lastError = ref<string | null>(null)

let messageUnlisten: (() => void) | null = null
let metaUnlisten: (() => void) | null = null
let listenerSetup: Promise<void> | null = null
let profileGeneration = 0
/** The page view that last entered a classroom; only it may clear the state. */
let activeView = 0

function isCurrentProfile(generation: number): boolean {
  return generation === profileGeneration
}

// ── Tauri event setup ──────────────────────────────────────────────

async function setupEventListeners() {
  if (messageUnlisten && metaUnlisten) return
  if (listenerSetup) return listenerSetup

  const generation = profileGeneration
  const setup = (async () => {
    const { listen } = await import('@tauri-apps/api/event')
    if (!isCurrentProfile(generation)) return

    let nextMessageUnlisten: (() => void) | null = null
    let nextMetaUnlisten: (() => void) | null = null
    try {
      nextMessageUnlisten = await listen<ClassroomMessageEvent>('classroom:message', (event) => {
        if (!isCurrentProfile(generation)) return
        const { channel_id, message } = event.payload
        const current = messages.value[channel_id] ?? []
        // Deduplicate by id
        if (!current.find((m) => m.id === message.id)) {
          messages.value = {
            ...messages.value,
            [channel_id]: [
              ...current,
              {
                id: message.id,
                channel_id: message.channel_id,
                classroom_id: message.classroom_id,
                sender_address: message.sender_address,
                sender_name: message.sender_name,
                content: message.content,
                deleted: false,
                edited_at: null,
                sent_at: message.sent_at,
                received_at: new Date().toISOString(),
              },
            ],
          }
        }
      })
      if (!isCurrentProfile(generation)) return

      nextMetaUnlisten = await listen<ClassroomMetaEvent>('classroom:meta', (event) => {
        if (!isCurrentProfile(generation)) return
        void applyMetaEvent(event.payload)
      })
      if (!isCurrentProfile(generation)) return

      messageUnlisten = nextMessageUnlisten
      metaUnlisten = nextMetaUnlisten
      nextMessageUnlisten = null
      nextMetaUnlisten = null
    } finally {
      nextMessageUnlisten?.()
      nextMetaUnlisten?.()
    }
  })()
  listenerSetup = setup
  try {
    await setup
  } finally {
    if (listenerSetup === setup) listenerSetup = null
  }
}

function teardownEventListeners() {
  if (messageUnlisten) {
    messageUnlisten()
    messageUnlisten = null
  }
  if (metaUnlisten) {
    metaUnlisten()
    metaUnlisten = null
  }
}

function resetForProfileLock(): void {
  profileGeneration++
  listenerSetup = null
  classrooms.value = []
  currentClassroom.value = null
  channels.value = []
  members.value = []
  messages.value = {}
  joinRequests.value = []
  joins.value = []
  removedClassroomId.value = null
  activeCall.value = null
  loading.value = false
  lastError.value = null
  teardownEventListeners()
}

onProfileLocked(resetForProfileLock)

/**
 * Bring the screen in line with a classroom change that arrived over the
 * network. Membership, roles and channels are re-read from this device's
 * copy rather than patched from the event, so names always come from the
 * stored member list.
 */
async function applyMetaEvent(event: ClassroomMetaEvent) {
  const { classroom_id: id, event_type: type } = event
  const current = currentClassroom.value?.id === id
  switch (type) {
    case 'Synced':
    case 'Removed':
    case 'MemberDenied':
      await Promise.all([loadClassrooms({ quiet: true }), loadJoins()])
      if (current && type === 'Removed') {
        removedClassroomId.value = id
        clearCurrent()
      } else if (current) {
        await refreshCurrent(id)
      }
      return
    case 'JoinRequest':
      if (current) await refreshRequests(id)
      return
    case 'MemberApproved':
    case 'MemberLeft':
    case 'MemberKicked':
    case 'RoleChanged':
    case 'ChannelCreated':
    case 'ChannelDeleted':
      if (current) await refreshCurrent(id)
      return
    case 'CallStarted': {
      if (!current) return
      const d = (event.data ?? {}) as { call_id?: string; ticket?: string; started_by?: string }
      if (!d.call_id || !d.started_by) return
      activeCall.value = {
        id: d.call_id,
        classroom_id: id,
        channel_id: null,
        title: 'Voice Call',
        ticket: d.ticket ?? null,
        started_by: d.started_by,
        status: 'active',
        started_at: new Date().toISOString(),
        ended_at: null,
      }
      return
    }
    case 'CallEnded':
      if (current) activeCall.value = null
      return
  }
}

/** Re-read the open classroom, its channels, members and requests. */
async function refreshCurrent(id: string) {
  const generation = profileGeneration
  try {
    const [classroom, chans, mems] = await Promise.all([
      invoke<Classroom>('classroom_get', { classroomId: id }),
      invoke<ClassroomChannel[]>('classroom_list_channels', { classroomId: id }),
      invoke<ClassroomMember[]>('classroom_list_members', { classroomId: id }),
    ])
    if (!isCurrentProfile(generation) || currentClassroom.value?.id !== id) return
    currentClassroom.value = classroom
    channels.value = chans
    members.value = mems
    await refreshRequests(id)
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
  }
}

async function refreshRequests(id: string) {
  const generation = profileGeneration
  const role = currentClassroom.value?.my_role
  if (role !== 'owner' && role !== 'moderator') {
    joinRequests.value = []
    return
  }
  const requests = await invoke<JoinRequest[]>('classroom_list_join_requests', { classroomId: id })
  if (isCurrentProfile(generation) && currentClassroom.value?.id === id) joinRequests.value = requests
}

function clearCurrent() {
  currentClassroom.value = null
  channels.value = []
  members.value = []
  messages.value = {}
  joinRequests.value = []
  activeCall.value = null
}

// ── Public API ─────────────────────────────────────────────────────

async function loadClassrooms({ quiet = false }: { quiet?: boolean } = {}) {
  const generation = profileGeneration
  if (!quiet) {
    loading.value = true
    lastError.value = null
  }
  try {
    void setupEventListeners().catch(() => {})
    const loaded = await invoke<Classroom[]>('classroom_list')
    if (isCurrentProfile(generation)) classrooms.value = loaded
  } catch (e) {
    if (isCurrentProfile(generation) && !quiet) lastError.value = String(e)
  } finally {
    if (isCurrentProfile(generation) && !quiet) loading.value = false
  }
}

/** This device's own pending or turned-down requests to join. */
async function loadJoins() {
  const generation = profileGeneration
  try {
    const loaded = await invoke<ClassroomJoin[] | null>('classroom_list_joins')
    if (isCurrentProfile(generation)) joins.value = loaded ?? []
  } catch {
    // The list page shows classrooms without them.
  }
}

/** Ask to join with an invite someone shared. Throws when the invite is not valid. */
async function joinWithInvite(invite: string, message?: string): Promise<ClassroomJoin> {
  const generation = profileGeneration
  const join = await invoke<ClassroomJoin>('classroom_join_with_invite', {
    invite: invite.trim(),
    message: message?.trim() || null,
  })
  if (isCurrentProfile(generation)) {
    joins.value = [join, ...joins.value.filter((j) => j.classroom_id !== join.classroom_id)]
  }
  return join
}

async function cancelJoin(classroomId: string) {
  const generation = profileGeneration
  await invoke('classroom_cancel_join', { classroomId })
  if (isCurrentProfile(generation)) joins.value = joins.value.filter((j) => j.classroom_id !== classroomId)
}

/** Rename the classroom or change its description or icon (owner only). */
async function updateClassroom(
  classroomId: string,
  fields: { name: string; description: string | null; iconEmoji: string | null },
): Promise<Classroom> {
  const generation = profileGeneration
  const updated = await invoke<Classroom>('classroom_update', {
    classroomId,
    name: fields.name,
    description: fields.description,
    iconEmoji: fields.iconEmoji,
  })
  if (isCurrentProfile(generation)) {
    if (currentClassroom.value?.id === classroomId) currentClassroom.value = updated
    classrooms.value = classrooms.value.map((c) => (c.id === classroomId ? updated : c))
  }
  return updated
}

async function setMemberRole(classroomId: string, stakeAddress: string, role: 'member' | 'moderator') {
  await invoke('classroom_set_role', { classroomId, stakeAddress, role })
  if (currentClassroom.value?.id === classroomId) await refreshCurrent(classroomId)
}

async function removeMember(classroomId: string, stakeAddress: string) {
  await invoke('classroom_kick_member', { classroomId, stakeAddress })
  if (currentClassroom.value?.id === classroomId) await refreshCurrent(classroomId)
}

async function createClassroom(
  name: string,
  description?: string,
  iconEmoji?: string,
): Promise<Classroom | null> {
  const generation = profileGeneration
  try {
    const classroom = await invoke<Classroom>('classroom_create', {
      name,
      description: description ?? null,
      iconEmoji: iconEmoji ?? null,
    })
    if (!isCurrentProfile(generation)) return null
    classrooms.value = [...classrooms.value, classroom]
    return classroom
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    return null
  }
}

/**
 * Open a classroom for a page. Returns the view token to hand back to
 * `exitClassroom`, so a page leaving after the next one opened does not
 * clear what the next one loaded.
 */
async function enterClassroom(id: string): Promise<number> {
  const view = ++activeView
  const generation = profileGeneration
  if (currentClassroom.value?.id !== id) clearCurrent()
  removedClassroomId.value = null
  loading.value = true
  lastError.value = null
  try {
    await setupEventListeners()
    if (!isCurrentProfile(generation)) return view

    const [classroom, chans, mems] = await Promise.all([
      invoke<Classroom>('classroom_get', { classroomId: id }),
      invoke<ClassroomChannel[]>('classroom_list_channels', { classroomId: id }),
      invoke<ClassroomMember[]>('classroom_list_members', { classroomId: id }),
    ])

    if (!isCurrentProfile(generation) || view !== activeView) return view
    currentClassroom.value = classroom
    channels.value = chans
    members.value = mems

    // Make sure this classroom's topics are joined now rather than on the
    // next background pass.
    await invoke('classroom_subscribe', { classroomId: id }).catch(() => {})
    if (!isCurrentProfile(generation) || view !== activeView) return view

    // Load active call if any
    const call = await invoke<ClassroomCall | null>('classroom_get_active_call', {
      classroomId: id,
    })
    if (!isCurrentProfile(generation) || view !== activeView) return view
    activeCall.value = call

    await refreshRequests(id)
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
  } finally {
    if (isCurrentProfile(generation)) loading.value = false
  }
  return view
}

/**
 * Close the classroom a page opened. The device stays in the classroom's
 * topics: the background sync keeps every classroom it belongs to current.
 */
function exitClassroom(view: number) {
  if (view !== activeView) return
  clearCurrent()
}

async function loadMessages(channelId: string, beforeId?: string) {
  const generation = profileGeneration
  try {
    const msgs = await invoke<ClassroomMessage[]>('classroom_get_messages', {
      channelId,
      beforeId: beforeId ?? null,
      limit: 50,
    })
    if (!isCurrentProfile(generation)) return
    // Merge with existing (avoid duplicates)
    const existing = messages.value[channelId] ?? []
    const existingIds = new Set(existing.map((m) => m.id))
    const newMsgs = msgs.filter((m) => !existingIds.has(m.id))
    messages.value = {
      ...messages.value,
      [channelId]: beforeId
        ? [...newMsgs, ...existing] // prepend older messages
        : [...existing, ...newMsgs],
    }
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
  }
}

async function sendMessage(
  channelId: string,
  content: string,
): Promise<ClassroomMessage | null> {
  const generation = profileGeneration
  try {
    const msg = await invoke<ClassroomMessage>('classroom_send_message', {
      channelId,
      content,
    })
    if (!isCurrentProfile(generation)) return null
    const current = messages.value[channelId] ?? []
    if (!current.find((m) => m.id === msg.id)) {
      messages.value = {
        ...messages.value,
        [channelId]: [...current, msg],
      }
    }
    return msg
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    return null
  }
}

async function deleteMessage(messageId: string, channelId: string) {
  const generation = profileGeneration
  try {
    await invoke('classroom_delete_message', { messageId })
    if (!isCurrentProfile(generation)) return
    messages.value = {
      ...messages.value,
      [channelId]: (messages.value[channelId] ?? []).map((m) =>
        m.id === messageId ? { ...m, deleted: true, content: '[deleted]' } : m,
      ),
    }
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
  }
}

async function approveRequest(classroomId: string, stakeAddress: string) {
  const generation = profileGeneration
  try {
    await invoke('classroom_approve_member', { classroomId, stakeAddress })
    if (!isCurrentProfile(generation)) return
    joinRequests.value = joinRequests.value.filter(
      (r) => !(r.classroom_id === classroomId && r.stake_address === stakeAddress),
    )
    if (currentClassroom.value?.id === classroomId) await refreshCurrent(classroomId)
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    throw e
  }
}

async function denyRequest(classroomId: string, stakeAddress: string) {
  const generation = profileGeneration
  try {
    await invoke('classroom_deny_member', { classroomId, stakeAddress })
    if (!isCurrentProfile(generation)) return
    joinRequests.value = joinRequests.value.filter(
      (r) => !(r.classroom_id === classroomId && r.stake_address === stakeAddress),
    )
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    throw e
  }
}

async function leaveClassroom(classroomId: string) {
  const generation = profileGeneration
  try {
    await invoke('classroom_leave', { classroomId })
    if (!isCurrentProfile(generation)) return
    classrooms.value = classrooms.value.filter((c) => c.id !== classroomId)
    if (currentClassroom.value?.id === classroomId) clearCurrent()
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    throw e
  }
}

async function createChannel(
  classroomId: string,
  name: string,
  description?: string,
  channelType?: string,
): Promise<ClassroomChannel | null> {
  const generation = profileGeneration
  try {
    const channel = await invoke<ClassroomChannel>('classroom_create_channel', {
      classroomId,
      name,
      description: description ?? null,
      channelType: channelType ?? 'text',
    })
    if (!isCurrentProfile(generation)) return null
    channels.value = [...channels.value, channel].sort((a, b) => a.position - b.position)
    return channel
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    return null
  }
}

async function startCall(classroomId: string): Promise<ClassroomCall | null> {
  const generation = profileGeneration
  try {
    const call = await invoke<ClassroomCall>('classroom_start_call', {
      classroomId,
      channelId: null,
      displayName: null,
      cameraId: null,
      micId: null,
      speakerId: null,
    })
    if (!isCurrentProfile(generation)) return null
    activeCall.value = call
    return call
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    return null
  }
}

async function joinCall(callId: string): Promise<void> {
  const generation = profileGeneration
  try {
    await invoke('classroom_join_call', {
      callId,
      displayName: null,
      cameraId: null,
      micId: null,
      speakerId: null,
    })
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    throw e
  }
}

async function endCall(callId: string): Promise<void> {
  const generation = profileGeneration
  try {
    await invoke('classroom_end_call', { callId })
    if (!isCurrentProfile(generation)) return
    activeCall.value = null
  } catch (e) {
    if (isCurrentProfile(generation)) lastError.value = String(e)
    throw e
  }
}

function clearError() {
  lastError.value = null
}

export function useClassroom() {
  return {
    // State (readonly)
    classrooms: readonly(classrooms),
    currentClassroom: readonly(currentClassroom),
    channels: readonly(channels),
    members: readonly(members),
    messages: readonly(messages),
    joinRequests: readonly(joinRequests),
    joins: readonly(joins),
    removedClassroomId: readonly(removedClassroomId),
    activeCall: readonly(activeCall),
    loading: readonly(loading),
    lastError: readonly(lastError),

    // Actions
    loadClassrooms,
    createClassroom,
    enterClassroom,
    exitClassroom,
    loadMessages,
    sendMessage,
    deleteMessage,
    loadJoins,
    joinWithInvite,
    cancelJoin,
    updateClassroom,
    setMemberRole,
    removeMember,
    approveRequest,
    denyRequest,
    leaveClassroom,
    createChannel,
    startCall,
    joinCall,
    endCall,
    clearError,
  }
}
