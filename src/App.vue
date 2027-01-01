<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watchEffect } from 'vue'
import { profileLanding } from '@/composables/profileLanding'
import { clearInitialNavigationError, getInitialNavigationError, profileAccess } from '@/router'
import { useRoute, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles, onProfileLocked, onProfileReady } from '@/composables/useProfiles'
import {
  classifyStartupError,
  reportStartupError,
  reportStartupStage,
  reportStartupWarning,
  useStartupDiagnostics,
  waitForRouterReady,
  withStartupTimeout,
} from '@/composables/appStartup'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { installP2PAutostart } from '@/composables/useP2P'
import { initTheme, initThemeFromSettings } from '@/composables/useTheme'
import { initAppearanceFromSettings } from '@/composables/useAppearance'
import { initLocaleFromSettings } from '@/composables/useLocale'
import { initShortcutsFromSettings } from '@/composables/useKeyboardShortcuts'
import { initTouchGesturesFromSettings, useTouchGestures } from '@/composables/useTouchGestures'
import { initAutomationEvents } from '@/composables/useAutomationEvents'
import { initSentinelFlagsFromSettings, useSentinel } from '@/composables/useSentinel'
import { initUpdateCheck } from '@/composables/useAppUpdate'
import { clearSettingsCache, useSettings } from '@/composables/useSettings'
import { isMac } from '@/composables/usePlatform'
import { useSentinelView } from '@/composables/useSentinelView'
import { useDiagnostics } from '@/composables/useDiagnostics'
import { useDeepLinks } from '@/deeplink/useDeepLinks'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useNotifications } from '@/composables/useNotifications'
import { clearTranscriptChoices } from '@/utils/transcriptChoice'
import AppOpening from '@/components/auth/AppOpening.vue'
import AppStartupStatus from '@/components/auth/AppStartupStatus.vue'
import AppLockScreen from '@/components/auth/AppLockScreen.vue'
import SkillAtlasHost from '@/components/skills/SkillAtlasHost.vue'
import AppLayout from '@/layouts/AppLayout.vue'
import BlankLayout from '@/layouts/BlankLayout.vue'
import SentinelDebugPip from '@/components/integrity/SentinelDebugPip.vue'
import EvidenceConsentModal from '@/components/integrity/EvidenceConsentModal.vue'
import FlaggedRunNotice from '@/components/integrity/FlaggedRunNotice.vue'
import SentinelLiveIndicator from '@/components/integrity/SentinelLiveIndicator.vue'
import InstallCliDialog from '@/components/developer/InstallCliDialog.vue'
import DiagnosticsControls from '@/components/developer/DiagnosticsControls.vue'
import UpdateBanner from '@/components/update/UpdateBanner.vue'
import InterviewLinkConfirm from '@/components/organisations/InterviewLinkConfirm.vue'

const { invoke } = useLocalApi()
// Install opt-in device-scoped touch gesture listeners once at the app root.
useTouchGestures()

/** Matches `APPEAL_WINDOW_DAYS` in `sentinel::evidence`. */
const EVIDENCE_RETENTION_DAYS = 14
const {
  pendingEvidenceConsent,
  clearPendingEvidenceConsent,
  stopForProfileLock,
  hydrateBehavioralProfile,
} = useSentinel()
const diagnostics = useDiagnostics()
const sentinelView = useSentinelView()
const notifications = useNotifications()

// The inbox follows the profile: listeners and rows come up after unlock and
// go away on lock, so one profile's notifications never show for the next.
// Push registration and the OS permission prompt belong here too — after
// unlock, never on boot, so the first thing a new person sees is not a
// system dialog.
async function startNotifications() {
  const session = getProfileSessionToken()
  await notifications.init()
  if (!session || session !== getProfileSessionToken()) return
  void notifications.requestPermission()
  void notifications.reconcilePush()
}
function onSentinelShortcut(event: KeyboardEvent) {
  if (isUnlocked.value && (event.metaKey || event.ctrlKey) && event.shiftKey && !event.altKey && event.code === 'KeyS') {
    event.preventDefault()
    sentinelView.toggle()
  }
}


// Apply stored theme immediately (before first render)
initTheme()

// Cmd/Ctrl + vertical scroll → horizontal scroll in overflow-x containers.
function onWheel(e: WheelEvent) {
  const mod = isMac ? e.metaKey : e.ctrlKey
  if (!mod) return
  // Only act on vertical wheel deltas.
  if (e.deltaY === 0) return
  const target = e.target as HTMLElement | null
  if (!target) return
  const scroller = target.closest('.overflow-x-auto, .scrollbar-thin') as HTMLElement | null
  if (!scroller) return
  // If the container can scroll horizontally, redirect.
  if (scroller.scrollWidth <= scroller.clientWidth) return
  e.preventDefault()
  scroller.scrollLeft += e.deltaY
}

const route = useRoute()
const router = useRouter()
const { initialize, profiles, isUnlocked, isLockBlocked, lockState, lockProfile } = useProfiles()
const { refreshAccountStatus } = useAccountStatus()
installP2PAutostart()
const { stage: startupStage, errorCode: startupErrorCode, failedStage: startupFailedStage } = useStartupDiagnostics()

const ready = ref(false)
let startupInFlight = false
const isPublicRoute = computed(
  () => route.name === 'profiles' || route.name === 'onboarding' || route.name === 'incompatible-data',
)
const showLockScreen = computed(() => isLockBlocked.value || (ready.value && !isUnlocked.value && !isPublicRoute.value))

watchEffect(() => {
  if (ready.value && !isUnlocked.value && !isLockBlocked.value && !isPublicRoute.value) {
    void router.replace('/profiles')
  }
})

async function retryLock() {
  try {
    await lockProfile()
  } catch {
    // The lock screen keeps the failure visible and permits another retry.
  }
}

const layout = computed(() => {
  const meta = route.meta?.layout as string | undefined
  if (meta === 'blank') return BlankLayout
  return AppLayout
})

/**
 * Hydrate all per-profile settings consumers from the backend.
 * Called once a profile is unlocked. Safe to call repeatedly —
 * each `initXFromSettings` is idempotent.
 */
onProfileReady(async () => {
  const session = getProfileSessionToken()
  await hydrateProfileScopedState()
  if (session !== getProfileSessionToken()) return
  await diagnostics.initialize().catch(() => reportStartupWarning('hydrate', 'diagnostics_init_failed'))
  if (session !== getProfileSessionToken()) return
  // Unlock just blurred/destroyed the password field; clear any leaked
  // Secure Event Input now (no focus event fires since the window is
  // already key).
  void invoke('release_secure_input').catch(() => {})
  // Anything this device still owes a service: a learner who deleted evidence
  // they had released, while offline or with the service down, asked for a
  // copy on somebody else's disk to be destroyed. That request is queued here
  // and is owed until it lands. Retrying it only when the Integrity settings
  // page happens to be opened would make it depend on the person going back to
  // check up on a deletion they were already told had been requested.
  //
  // Needs the vault, which is why it is here rather than in the Rust unlock
  // path: the withdrawal is signed with the learner's own key.
  void invoke('holder_retry_withdrawals').catch(() => {})
  void startNotifications().catch(() => reportStartupWarning('hydrate', 'notifications_start_failed'))
  void initAutomationEvents().catch(() => reportStartupWarning('hydrate', 'automation_events_init_failed'))
})
onProfileLocked(async () => {
  notifications.teardown()
  // Drop the in-memory settings cache so the picker (and the next
  // profile that unlocks) does not flash the previously-active
  // profile's preferences.
  try {
    await stopForProfileLock()
  } finally {
    diagnostics.resetForProfileLock()
    sentinelView.close()
    clearPendingEvidenceConsent()
    clearTranscriptChoices()
    clearSettingsCache()
  }
})

async function hydrateProfileScopedState() {
  try {
    await useSettings().initialize()
    await Promise.all([
      initThemeFromSettings(),
      initAppearanceFromSettings(),
      initLocaleFromSettings(),
      initShortcutsFromSettings(),
      initTouchGesturesFromSettings(),
      initSentinelFlagsFromSettings(),
      hydrateBehavioralProfile(),
    ])
  } catch {
    reportStartupWarning('hydrate', 'settings_hydration_failed')
  }
}

// macOS WKWebView leaks Secure Event Input after a password field is
// focused then navigated away from, which suppresses global hotkey tools
// (CGEventTaps) while Alexandria is foreground. WebKit re-asserts the
// leaked state each time the window becomes key, so clear it on every
// focus — but never while a password field is genuinely focused, so real
// password entry stays protected.
function onWindowFocus() {
  const el = document.activeElement as HTMLInputElement | null
  if (el && el.tagName === 'INPUT' && el.type === 'password') return
  void invoke('release_secure_input').catch(() => {})
}

// Same leak, intra-window variant. `onWindowFocus` only fires on a window
// focus transition, so it misses the case where a password field is blurred
// while the window stays key — e.g. entering a vault password in Settings or
// Onboarding, then clicking elsewhere in the app without ever switching away.
// `focusout` bubbles (unlike `blur`), so one document listener covers every
// password field. Release when focus leaves a password field for anything
// that is not itself a password field.
function onFocusOut(e: FocusEvent) {
  const from = e.target as HTMLElement | null
  if (!(from instanceof HTMLInputElement) || from.type !== 'password') return
  const to = e.relatedTarget as HTMLElement | null
  if (to instanceof HTMLInputElement && to.type === 'password') return
  void invoke('release_secure_input').catch(() => {})
}

async function runStartup() {
  if (startupInFlight || ready.value) return
  startupInFlight = true
  try {
    reportStartupStage('boot')
    const state = await withStartupTimeout(initialize(), 12_000, 'profiles_initialize')

    // A boot redirect issued while the initial navigation is still resolving
    // is cancelled by it, and the watchEffect above then sends the window to
    // the picker instead. Bound the wait and observe router.onError so a
    // failed initial navigation (e.g. a rejected lazy chunk before isReady())
    // never deadlocks startup indefinitely.
    reportStartupStage('router:ready', state)
    try {
      await waitForRouterReady(router, 4_000, getInitialNavigationError)
    } catch (routerErr) {
      clearInitialNavigationError()
      const warningCode = classifyStartupError('router:ready', routerErr) === 'timeout'
        ? 'router_ready_timeout'
        : 'router_ready_failed'
      reportStartupWarning('router:ready', warningCode)
    }

    reportStartupStage('router:redirect', state)
    if (state === 'incompatible') {
      await withStartupTimeout(router.replace('/incompatible-data'), 8_000, 'router_redirect')
    } else if (state === 'onboarding' && route.name !== 'onboarding') {
      await withStartupTimeout(router.replace('/onboarding'), 8_000, 'router_redirect')
    } else if (state === 'picker' && route.name !== 'profiles' && route.name !== 'onboarding') {
      await withStartupTimeout(router.replace('/profiles'), 8_000, 'router_redirect')
    } else if (state === 'ready') {
      reportStartupStage('hydrate')
      await hydrateProfileScopedState()
      await diagnostics.initialize().catch(() => reportStartupWarning('hydrate', 'diagnostics_init_failed'))
      // A gated minor profile (awaiting guardian activation) must land on
      // the gate, not the app. The router guard covers later navigations;
      // this covers the initial one, which resolves before initialize().
      await refreshAccountStatus()
      const access = await profileAccess(route)
      if (access !== true) await withStartupTimeout(router.replace(access), 8_000, 'router_redirect')
      else if (route.fullPath === '/home' && !useDeepLinks().hasUnlockDestination()) {
        const path = await profileLanding()
        if (path && path !== '/home' && route.fullPath === '/home' && !useDeepLinks().hasUnlockDestination()) {
          await withStartupTimeout(router.replace(path), 8_000, 'router_redirect')
        }
      }
      // Warm start with a profile already unlocked: onProfileReady did not
      // fire, so bring the inbox and foreground automation scheduler up here.
      void startNotifications().catch(() => reportStartupWarning('hydrate', 'notifications_start_failed'))
      void initAutomationEvents().catch(() => reportStartupWarning('hydrate', 'automation_events_init_failed'))
    }

    reportStartupStage('ready')
    ready.value = true

    // Start deep-link handling after the boot route is resolved: a cold-start
    // URL dispatches now (navigating if a profile is already unlocked, else
    // queuing until one unlocks). Warm opens are handled for the app's lifetime.
    void useDeepLinks().init()
    void notifications.initOpens()

    // Silent, fail-closed check for a signed update — reveals the banner only
    // when one is genuinely available. Desktop Tauri only; inert elsewhere.
    initUpdateCheck()
  } catch (err) {
    reportStartupError(startupStage.value, err)
  } finally {
    startupInFlight = false
  }
}

onMounted(() => {
  window.addEventListener('keydown', onSentinelShortcut)
  document.addEventListener('wheel', onWheel, { passive: false })
  window.addEventListener('focus', onWindowFocus)
  document.addEventListener('focusout', onFocusOut)

  void runStartup()
})

onUnmounted(() => {
  window.removeEventListener('keydown', onSentinelShortcut)
  document.removeEventListener('wheel', onWheel)
  window.removeEventListener('focus', onWindowFocus)
  document.removeEventListener('focusout', onFocusOut)
})
</script>

<template>
  <SkillAtlasHost />
  <AppOpening :ready="ready || showLockScreen" :failed="!ready && !showLockScreen && startupErrorCode !== null" />
  <AppLockScreen v-if="showLockScreen" :profiles="profiles" :state="lockState === 'failed' ? 'failed' : 'locking'" @retry="retryLock" />
  <AppStartupStatus
    v-else-if="!ready"
    :stage="startupFailedStage ?? startupStage"
    :error-code="startupErrorCode"
    @retry="runStartup"
  />
  <component v-else :is="layout">
    <router-view :key="route.name === 'course-detail' || route.name === 'guardian-child-detail' || route.name === 'interview-room' || route.name === 'interview-session' || route.name === 'panel-session' ? route.path : undefined" />
  </component>

  <!-- Signed-update prompt; self-hides until a check finds an update. -->
  <UpdateBanner />

  <!-- Live Sentinel observability PiP. It is not mounted outside explicit
       diagnostics mode, so its listeners and camera cannot survive exit. -->
  <SentinelDebugPip :key="String(diagnostics.enabled.value)" v-if="isUnlocked && (diagnostics.enabled.value || sentinelView.visible.value)" :initially-open="!diagnostics.enabled.value" @close="sentinelView.close" />

  <!-- Shows what Sentinel can see while a session is running, so avoidable
       flags can be avoided. Self-hides when no session is active. -->
  <SentinelLiveIndicator v-if="isUnlocked" />

  <!-- Offers the evidence decision when a session ends flagged. Mounted at the
       root because the assessment view that was running is usually gone by the
       time the session ends, and a learner must not miss this — it is the only
       moment the decision is theirs to make. -->
  <EvidenceConsentModal
    v-if="isUnlocked && pendingEvidenceConsent"
    :open="true"
    :session-id="pendingEvidenceConsent.sessionId"
    :reasons="pendingEvidenceConsent.reasons"
    :retention-days="EVIDENCE_RETENTION_DAYS"
    @close="clearPendingEvidenceConsent()"
    @decided="clearPendingEvidenceConsent()"
  />

  <!-- Says so when a service has flagged one of this person's assessments.
       Mounted at the root, and not on the Integrity settings page, because
       finding out you have been accused of something by happening to open a
       settings page is not being told. Self-hides when there is nothing new. -->
  <FlaggedRunNotice v-if="isUnlocked" />

  <!-- CLI installer — available only from explicit diagnostics mode. -->
  <InstallCliDialog v-if="!showLockScreen && diagnostics.enabled.value" />

  <DiagnosticsControls v-if="isUnlocked" />
  <InterviewLinkConfirm v-if="isUnlocked" />
</template>
