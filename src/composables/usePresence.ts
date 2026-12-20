// Online status dots. The backend keeps what this device heard about other
// people, already cut down to what each of them allows; this composable
// mirrors it, ticks a clock for "Seen 15 min ago", turns each person into a
// dot for the place it shows in, and tells the backend whether Alexandria is
// in front of this person right now. `presence:changed` says when to ask
// again. The person's own choices live in settings (`presence.*`); a
// guardian's choices for a child go through the guardian link.

import { computed, effectScope, readonly, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { listen } from '@tauri-apps/api/event'

import {
  placesFrom,
  presenceDot,
  type Audience,
  type ChildAudience,
  type ChildLastSeen,
  type ChildRules,
  type LastSeenFormat,
  type Presence,
  type PresencePlace,
  type PresenceView,
} from '@/utils/presence'

import { useLocalApi } from './useLocalApi'
import { onProfileLocked, onProfileReady } from './useProfiles'
import { useSetting } from './useSettings'

const { invoke } = useLocalApi()

/** This person's own status as others see it. */
export interface MyPresence {
  /** A guardian decides; the person's own choices count for nothing. */
  supervised: boolean
  reach: 'everyone' | 'shared' | 'guardians' | 'nobody'
  last_seen: LastSeenFormat | null
  rules: ChildRules | null
  guardian_name: string | null
}

const views = ref<ReadonlyMap<string, PresenceView>>(new Map())
const mine = ref<MyPresence | null>(null)
const now = ref(Math.floor(Date.now() / 1000))
let generation = 0
let started = false
let lastReported: boolean | null = null

/** Labels move in minutes; a few ticks a minute keeps them right. */
const CLOCK_MS = 20_000
/** Events drive refreshes; this only covers a missed one. */
const FALLBACK_MS = 30_000

type Settings = {
  audience: ReturnType<typeof useSetting<string>>
  lastSeen: ReturnType<typeof useSetting<string>>
  hide: ReturnType<typeof useSetting<boolean>>
  showIn: ReturnType<typeof useSetting<unknown>>
  childrenSame: ReturnType<typeof useSetting<boolean>>
}
let settings: Settings | undefined
function presenceSettings(): Settings {
  settings ??= effectScope(true).run(() => {
    const made: Settings = {
      audience: useSetting<string>('presence.audience'),
      lastSeen: useSetting<string>('presence.last_seen'),
      hide: useSetting<boolean>('presence.hide_last_seen'),
      showIn: useSetting<unknown>('presence.show_in'),
      childrenSame: useSetting<boolean>('presence.children_same'),
    }
    // Any change to my own choices changes what others see of me.
    watch(() => [made.audience.ref.value, made.lastSeen.ref.value, made.hide.ref.value], () => {
      if (!started) return
      void refreshMine()
      void refresh()
    })
    return made
  })!
  return settings
}

async function refresh(): Promise<void> {
  const current = generation
  try {
    const next = await invoke<PresenceView[]>('presence_list')
    if (current === generation) views.value = new Map(next.map(v => [v.did, v]))
  } catch {
    // The next event or fallback tick asks again.
  }
}

async function refreshMine(): Promise<void> {
  const current = generation
  try {
    const next = await invoke<MyPresence>('presence_mine')
    if (current === generation) mine.value = next
  } catch {
    // Keep what we had.
  }
}

/** Alexandria is in front of this person: visible and focused. */
function onScreen(): boolean {
  return document.visibilityState === 'visible' && document.hasFocus()
}

async function report(force = false): Promise<void> {
  const value = onScreen()
  if (!force && value === lastReported) return
  lastReported = value
  try {
    await invoke('presence_set_on_screen', { onScreen: value })
  } catch {
    lastReported = null
  }
}

function onChange() {
  void report()
  if (document.visibilityState === 'visible') void refresh()
}

/**
 * Starts reporting and listening, once, for the life of the app. The app
 * shell calls it; pages only read.
 */
export function startPresence(): void {
  if (started || typeof document === 'undefined') return
  started = true
  presenceSettings()
  onProfileReady(() => {
    void report(true)
    void refresh()
    void refreshMine()
  })
  onProfileLocked(() => {
    generation += 1
    views.value = new Map()
    mine.value = null
  })
  document.addEventListener('visibilitychange', onChange)
  window.addEventListener('focus', onChange)
  window.addEventListener('blur', onChange)
  window.addEventListener('pagehide', onChange)
  setInterval(() => { now.value = Math.floor(Date.now() / 1000) }, CLOCK_MS)
  setInterval(() => { if (document.visibilityState === 'visible') void refresh() }, FALLBACK_MS)
  void (async () => {
    try {
      await listen('presence:changed', () => { void refresh() })
    } catch {
      // No event bridge (tests, browser preview): the fallback timer refreshes.
    }
  })()
  void report(true)
  void refresh()
  void refreshMine()
}

/** The places I picked to see other people's dots in. */
const places = computed(() => placesFrom(presenceSettings().showIn.ref.value))


async function setPlaces(next: readonly PresencePlace[]): Promise<void> {
  await presenceSettings().showIn.set([...next])
}

/** On a guardian's device: what it chose for the child behind `linkId`. */
function childRules(linkId: string): Promise<ChildRules> {
  return invoke<ChildRules>('presence_child_rules', { linkId })
}

/** On a guardian's device: the same choice for each of `linkIds`. */
function setChildRules(linkIds: readonly string[], rules: ChildRules): Promise<void> {
  return invoke<void>('presence_set_child_rules', { linkIds: [...linkIds], audience: rules.audience, lastSeen: rules.last_seen })
}

/** Call from a component's setup: labels use that component's locale. */
export function usePresence() {
  const s = presenceSettings()
  const { t, locale } = useI18n()
  /** Someone's dot in `place`, or null when there is none to show. */
  function presenceFor(did: string | null | undefined, place: PresencePlace): Presence | null {
    if (!did || !places.value.has(place)) return null
    const view = views.value.get(did)
    if (!view) return null
    return presenceDot(view, now.value, t, locale.value)
  }
  return {
    views: readonly(views),
    mine: readonly(mine),
    now: readonly(now),
    places,
    audience: computed(() => (s.audience.ref.value ?? 'shared') as Audience),
    lastSeen: computed(() => (s.lastSeen.ref.value ?? 'roughly') as LastSeenFormat),
    hideLastSeen: computed(() => s.hide.ref.value === true),
    childrenSame: computed(() => s.childrenSame.ref.value !== false),
    setAudience: (value: Audience) => s.audience.set(value),
    setLastSeen: (value: LastSeenFormat) => s.lastSeen.set(value),
    setHideLastSeen: (value: boolean) => s.hide.set(value),
    setChildrenSame: (value: boolean) => s.childrenSame.set(value),
    resetPlaces: () => s.showIn.reset(),
    setPlaces,
    presenceFor,
    childRules,
    setChildRules,
    refresh,
    refreshMine,
  }
}

export type { Audience, ChildAudience, ChildLastSeen, ChildRules, LastSeenFormat, Presence, PresencePlace }
