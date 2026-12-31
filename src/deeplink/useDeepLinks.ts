// Deep-link runtime: subscribes to opened `alexandria://` / https app-link
// URLs, parses them, and routes — but only once a profile is unlocked. A link
// received on the picker / onboarding / unlock screens is queued and replayed
// the instant a profile becomes ready (unlock, create, or restore). Singleton,
// mirroring the lazy-listener pattern in `useSettings`.
//
// It is also the one door every other "take me there" goes through: a
// notification tap (banner, push, or a row in the inbox) hands its route or
// link to `openPath` / `openLink`, so one allowlist, one hold-until-unlocked
// queue and one set of special cases serve them all.

import { useAccountStatus } from '@/composables/useAccountStatus'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useLocalApi } from '@/composables/useLocalApi'
import type { NotificationOpen } from '@/types'
import { isNavigationFailure, NavigationFailureType, type RouteLocationRaw } from 'vue-router'
import type { UnlistenFn } from '@tauri-apps/api/event'
import router from '@/router'
import { useProfiles, onProfileReady } from '@/composables/useProfiles'
import { isInAppPath, parseDeepLink, type DeepLinkTarget } from './parse'
import { confirmInterviewLink } from './confirmInterviewLink'

/** What the backend reads from a panel link without contacting its server. */
interface PanelLinkCheck {
  host: string
  sessionId: string | null
}

let initialized = false
let replayRegistered = false
let unlisten: UnlistenFn | null = null
let pending: DeepLinkTarget | null = null
let notification: NotificationOpen | null = null
let pendingProfile: string | null = null
const consumed = new Set<string>()
let navigating: Promise<void> | null = null
let destinationSession: string | null | undefined

function hasUnlockDestination(): boolean {
  return destinationSession !== undefined && destinationSession === getProfileSessionToken()
}

async function replay(): Promise<void> {
  if (navigating) return navigating
  if (!useProfiles().isUnlocked.value || !pending) return
  if (pendingProfile && pendingProfile !== useProfiles().activeProfileId.value) return
  const target = pending
  const intent = notification
  const session = getProfileSessionToken()
  navigating = (async () => {
    let destination = target
    if (intent && !intent.route) {
      const resolved = await useLocalApi().invoke<NotificationOpen | null>('notifications_pending_open')
      if (session !== getProfileSessionToken() || pending !== target || !resolved
        || resolved.id !== intent.id || resolved.profile_id !== intent.profile_id
        || !isInAppPath(resolved.route)) return
      destination = { kind: 'route', path: resolved.route }
    }
    if (!await navigate(destination)) return
    if (session !== getProfileSessionToken()) return
    destinationSession = session
    if (intent) {
      consumed.add(intent.id)
      await useLocalApi().invoke('notifications_consume_open', { id: intent.id }).catch(() => {})
    }
    if (pending === target) { pending = null; notification = null }
  })()
  try { await navigating } finally {
    navigating = null
    if (pending && pending !== target) await replay()
  }
}

async function openNotification(intent: NotificationOpen): Promise<void> {
  if (!intent.id || !intent.profile_id || (intent.route !== '' && !isInAppPath(intent.route))) return
  if (consumed.has(intent.id) || notification?.id === intent.id) return
  ensureReplay()
  pending = { kind: 'route', path: intent.route }
  notification = intent
  pendingProfile = intent.profile_id
  await replay()
}

/** Does this path resolve to a real registered route? (open-redirect guard) */
function isKnownRoute(path: string): boolean {
  try {
    const route = router.resolve(path)
    return route.matched.length > 0 && route.name !== 'not-found'
  } catch {
    return false
  }
}

async function pushForSession(to: RouteLocationRaw, current: () => boolean): Promise<boolean> {
  const path = router.resolve(to).fullPath
  // Router guards and lazy components can await after openTarget has checked
  // the session. Recheck at the final navigation boundary, before commitment.
  const removeGuard = router.beforeResolve(next => next.fullPath !== path || current())
  try {
    const failure = await router.push(to)
    return current()
      && (!failure || isNavigationFailure(failure, NavigationFailureType.duplicated))
      && router.currentRoute.value.fullPath === path
  } finally {
    removeGuard()
  }
}

async function navigate(target: DeepLinkTarget): Promise<boolean> {
  const session = getProfileSessionToken()
  const current = () => session === getProfileSessionToken() && useProfiles().isUnlocked.value
  if (!current()) return false
  if (target.kind === 'guardian-accept') {
    // Hand the code to the guardian dashboard, which prompts the parent to
    // confirm and runs `guardian_accept_invite` (surfaces its own errors).
    return pushForSession({ path: '/guardian', query: { accept: target.code } }, current)
  }
  if (target.kind === 'interview-panel') {
    // Opening the link contacts the server it names, so a link from outside
    // the app is confirmed first, naming that host. A seat this device has
    // already opened reopens without asking. A link the backend refuses is
    // dropped with nothing opened.
    const { usePanel } = await import('@/composables/usePanel')
    if (!current()) return false
    try {
      const check = await useLocalApi().invoke<PanelLinkCheck>('interview_panel_check_link', { link: target.link })
      if (!current()) return false
      if (!check.sessionId && !await confirmInterviewLink(check.host)) {
        // Declined: the link is done with, not held for the next unlock.
        if (pending === target) pending = null
        return false
      }
      if (!current()) return false
      const seat = await usePanel().openLink(target.link)
      if (!current()) return false
      return await pushForSession(`/panel/${seat.sessionId}`, current)
    } catch (cause) {
      console.warn('could not open interview link', cause)
      return false
    }
  }
  if (target.kind === 'opportunity') {
    // Reading an opening contacts the Cloud the link names. The network's
    // own Cloud, or a listing this device already holds, opens at once; any
    // other Cloud is confirmed first, naming its host. The page reads the
    // staged listing, so an invitation token never enters a route.
    const { useOpportunities, OPENING_PATH } = await import('@/composables/useOpportunities')
    if (!current()) return false
    // A profile without Opportunities says so, and contacts nobody.
    const { loaded, openingsAvailable, refreshAccountStatus } = useAccountStatus()
    if (!loaded.value) await refreshAccountStatus()
    if (!current()) return false
    if (!openingsAvailable.value) return await pushForSession('/openings-unavailable', current)
    try {
      const opportunities = useOpportunities()
      const check = await opportunities.checkLink(target)
      if (!current()) return false
      if (check.opportunity_id && !target.invite) {
        return await pushForSession(`/opportunities/${check.opportunity_id}`, current)
      }
      if (!check.network_cloud && !check.opportunity_id && !await confirmInterviewLink(check.host, 'opportunity')) {
        // Declined: the link is done with, not held for the next unlock.
        if (pending === target) pending = null
        return false
      }
      if (!current()) return false
      opportunities.stage({ cloud: target.cloud, org: target.org, listing: target.listing, invite: target.invite, source: 'link' })
      return await pushForSession(OPENING_PATH, current)
    } catch (cause) {
      console.warn('could not open opportunity link', cause)
      return false
    }
  }
  if (target.kind === 'governance-genesis-locator') {
    return pushForSession({ path: '/community/import', query: { locator: target.locator } }, current)
  }
  if (!isKnownRoute(target.path)) return false
  return pushForSession(target.path, current)
}

/**
 * Replay a queued target on the next unlock/create/restore (warm or cold).
 * Registered once, by whichever caller comes first: `init` on boot, or a
 * notification that arrived before it.
 */
function ensureReplay(): void {
  if (replayRegistered) return
  replayRegistered = true
  onProfileReady(replay)
}

/**
 * Go to a parsed target — now if a profile is unlocked, else once one is. A
 * second target arriving while one is held replaces it: the most recent
 * thing the person asked for is the one they meant.
 */
async function openTarget(target: DeepLinkTarget): Promise<void> {
  ensureReplay()
  pending = target
  notification = null
  pendingProfile = useProfiles().isUnlocked.value ? useProfiles().activeProfileId.value : null
  await replay()
}

/**
 * Go to an in-app path. The same shape `alexandria://open?route=` accepts:
 * absolute, same-document, and known to the router (checked at navigation).
 */
async function openPath(path: string | null | undefined): Promise<void> {
  if (!isInAppPath(path)) return
  await openTarget({ kind: 'route', path })
}

/** Go wherever a raw deep-link URL points, if it is one of ours. */
async function openLink(raw: string): Promise<void> {
  const target = parseDeepLink(raw)
  if (!target) return
  await openTarget(target)
}

async function init(): Promise<void> {
  if (initialized) return
  initialized = true
  ensureReplay()

  // Plugin JS API is the single source of truth for opened URLs.
  let plugin: typeof import('@tauri-apps/plugin-deep-link') | null = null
  try {
    plugin = await import('@tauri-apps/plugin-deep-link')
  } catch {
    // Non-Tauri (browser dev) — nothing to subscribe to.
    return
  }

  // Cold start: the launching URL may already be queued by the OS.
  try {
    const urls = await plugin.getCurrent()
    for (const u of urls ?? []) void openLink(u)
  } catch {
    /* getCurrent throws outside a Tauri webview — ignore */
  }

  // Warm: fired on every subsequent open (incl. Windows/Linux second-launch
  // forwarded by single-instance, and macOS/mobile native delivery).
  try {
    unlisten = await plugin.onOpenUrl((urls) => {
      for (const u of urls) void openLink(u)
    })
  } catch {
    /* ignore in web dev */
  }
}

/** Tear down the URL listener (used only in teardown/tests). */
function dispose(): void {
  unlisten?.()
  unlisten = null
  initialized = false
  pending = null
  notification = null
  pendingProfile = null
  consumed.clear()
  destinationSession = undefined
}

export function useDeepLinks() {
  return { init, dispose, openTarget, openPath, openLink, openNotification, hasUnlockDestination }
}
