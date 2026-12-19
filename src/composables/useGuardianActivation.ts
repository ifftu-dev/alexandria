// Guardian links being made on this device, for the activation tracker on
// both sides: the learner's gate (and settings) and the adult's Notebooks
// page. The backend says whose turn it is; `guardian-activation:changed`
// says when to ask again. While a tracker is on screen this composable tells
// the backend so (the adult's device then tries every few seconds) and ticks
// a clock for countdowns and "seen … ago".

import { computed, onMounted, onUnmounted, readonly, ref } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'

import type { GuardianActivation } from '@/types'

import { useLocalApi } from './useLocalApi'
import { onProfileLocked, onProfileReady } from './useProfiles'

const { invoke } = useLocalApi()

const entries = ref<GuardianActivation[]>([])
const loaded = ref(false)
const failed = ref(false)
const now = ref(Date.now())
let generation = 0
let unlisten: UnlistenFn | null = null
let trackers = 0
let clock: ReturnType<typeof setInterval> | undefined
let heartbeat: ReturnType<typeof setInterval> | undefined
let fallback: ReturnType<typeof setInterval> | undefined

/** The backend counts a watch report for 20 s; report well inside that. */
const HEARTBEAT_MS = 8000
/** Events drive refreshes; this only covers a missed one. */
const FALLBACK_MS = 15000

async function refresh(): Promise<GuardianActivation[]> {
  const current = generation
  try {
    const next = await invoke<GuardianActivation[]>('guardian_activation_list')
    if (current === generation) {
      entries.value = next
      failed.value = false
    }
  } catch {
    if (current === generation) failed.value = true
  }
  if (current === generation) loaded.value = true
  return entries.value
}

async function startListening() {
  if (unlisten) return
  try {
    unlisten = await listen('guardian-activation:changed', () => { void refresh() })
  } catch {
    // No event bridge (tests, browser preview): the fallback timer refreshes.
  }
}

function visible(): boolean {
  return document.visibilityState !== 'hidden'
}

async function report() {
  try {
    await invoke('guardian_activation_watch', { visible: trackers > 0 && visible() })
  } catch {
    // The next heartbeat reports again.
  }
}

function onVisibility() {
  void report()
  if (visible()) void refresh()
}

function startTracking() {
  trackers += 1
  if (trackers > 1) return
  void startListening()
  void refresh()
  void report()
  clock = setInterval(() => { now.value = Date.now() }, 1000)
  heartbeat = setInterval(() => void report(), HEARTBEAT_MS)
  fallback = setInterval(() => { if (visible()) void refresh() }, FALLBACK_MS)
  document.addEventListener('visibilitychange', onVisibility)
}

function stopTracking() {
  trackers = Math.max(0, trackers - 1)
  if (trackers > 0) return
  clearInterval(clock)
  clearInterval(heartbeat)
  clearInterval(fallback)
  document.removeEventListener('visibilitychange', onVisibility)
  void report()
}

/** Learner side: a fresh code (the backend keeps it until an adult uses it). */
async function createInvite(): Promise<string> {
  const code = await invoke<string>('guardian_create_invite')
  await refresh()
  return code
}

/** Learner side: yes or no to an adult's offer. */
async function decide(offerId: string, accept: boolean): Promise<void> {
  try {
    await invoke('guardian_decide_offer', { id: offerId, accept })
  } finally {
    await refresh()
  }
}

/** Adult side: send the link request again now. */
async function retry(id: string): Promise<void> {
  await invoke('guardian_activation_retry', { id })
  now.value = Date.now()
  await refresh()
}

onProfileReady(() => {
  if (trackers > 0) void refresh()
})
onProfileLocked(() => {
  generation += 1
  entries.value = []
  loaded.value = false
  failed.value = false
  unlisten?.()
  unlisten = null
})

const childEntries = computed(() => entries.value.filter(e => e.side === 'child'))
const guardianEntries = computed(() => entries.value.filter(e => e.side === 'guardian'))

export function useGuardianActivation() {
  return {
    entries: readonly(entries),
    childEntries,
    guardianEntries,
    loaded: readonly(loaded),
    failed: readonly(failed),
    now: readonly(now),
    refresh,
    createInvite,
    decide,
    retry,
  }
}

/** Call from a component that shows a tracker: refreshes, ticks and tells
 *  the backend the tracker is on screen while it is mounted and visible. */
export function useActivationTracking() {
  onMounted(startTracking)
  onUnmounted(stopTracking)
  return useGuardianActivation()
}
