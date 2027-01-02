import { readonly, ref } from 'vue'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { relaunch } from '@tauri-apps/plugin-process'
import { useLocalApi } from '@/composables/useLocalApi'
import { getVersion } from '@tauri-apps/api/app'
import { isMobilePlatform, currentPlatform } from '@/composables/usePlatform'
import { errorMessage as messageOf } from '@/utils/errorMessage'

const { invoke } = useLocalApi()

/**
 * In-app auto-update flow (desktop only).
 *
 * The Rust side owns the entire check/download/verify/install pipeline via
 * `check_desktop_update` and `install_desktop_update` (requiring Tauri's
 * minisign signature and two detached SLH-DSA-SHA2-192s signatures, over the
 * downloaded bytes and over their version and platform, before calling
 * install). This composable is the frontend half: a silent check on launch
 * that surfaces a banner when an update is available, plus a manual "Check for
 * updates" control in Settings. Nothing downloads or installs without the user
 * asking.
 *
 * Guarded so it is inert outside a desktop Tauri runtime — the browser dev
 * server and mobile builds (which update through their app stores) never call
 * the desktop installer commands.
 */

export type UpdatePhase =
  | 'idle'
  | 'checking'
  | 'available'
  | 'uptodate'
  | 'downloading'
  | 'ready'
  | 'error'

interface DesktopUpdateInfo {
  version: string
  current_version: string
  body: string | null
}

type DesktopUpdateProgressEvent =
  | { event: 'started'; content_length: number | null }
  | { event: 'progress'; chunk_length: number }
  | { event: 'finished' }

const UPDATE_PROGRESS_EVENT = 'app-update-progress'

const phase = ref<UpdatePhase>('idle')
const availableVersion = ref<string | null>(null)
const currentVersion = ref<string | null>(null)
const releaseNotes = ref<string | null>(null)
/** 0–1 download progress, or null before download begins / when size unknown. */
const downloadProgress = ref<number | null>(null)
const errorMessage = ref<string | null>(null)
/** Dismissing the banner hides it until the next check finds a newer version. */
const bannerDismissed = ref(false)

/**
 * True when an update exists but can't be self-installed — i.e. on mobile,
 * where the tauri updater is unsupported and app stores forbid self-updating.
 * The banner then links out to the release page instead of offering Install.
 */
const manualOnly = ref(false)
/** Where to send the user to get the update manually (mobile). */
const manualUrl = ref<string | null>(null)

let hasPendingUpdate = false

/**
 * Desktop Tauri (macOS/Windows/Linux) — where the updater plugin can actually
 * download + install an update. Mobile is handled by the manual-notice path.
 */
function supported(): boolean {
  return !isMobilePlatform && currentPlatform !== 'unknown'
}

/** Compare dotted numeric cores (ignoring any `-prerelease` suffix). */
function isNewer(remote: string, local: string): boolean {
  const core = (v: string) => (v.split('-')[0] ?? '').split('.').map((n) => parseInt(n, 10) || 0)
  const r = core(remote)
  const l = core(local)
  for (let i = 0; i < Math.max(r.length, l.length); i++) {
    const a = r[i] ?? 0
    const b = l[i] ?? 0
    if (a !== b) return a > b
  }
  // Same numeric core: treat a differing string as "not newer" — alpha tracks
  // bump the core on every release, so this avoids nagging within a version.
  return false
}

/**
 * Mobile update notice: fetch the published manifest via the Rust command
 * (the webview CSP blocks a direct fetch to GitHub), compare to the running
 * version, and — if newer — surface a link-out banner. Never self-installs.
 */
async function checkMobileUpdate(): Promise<void> {
  try {
    const info = await invoke<{
      version: string
      notes: string
      releases_url: string
    } | null>('fetch_update_manifest')
    if (!info) return
    const current = await getVersion()
    if (isNewer(info.version, current)) {
      availableVersion.value = info.version
      currentVersion.value = current
      releaseNotes.value = info.notes || null
      manualUrl.value = info.releases_url
      manualOnly.value = true
      bannerDismissed.value = false
      phase.value = 'available'
    }
  } catch (e) {
    console.warn('[update] mobile check failed:', e)
  }
}

/**
 * Query the update endpoint. `silent` suppresses the "you're up to date" and
 * error states so the on-launch check never nags — it only ever reveals the
 * banner when an update genuinely exists.
 */
async function checkForUpdate(opts: { silent?: boolean } = {}): Promise<void> {
  if (phase.value === 'checking' || phase.value === 'downloading') return

  // Mobile can't self-install — fall back to the link-out notice.
  if (!supported()) {
    if (isMobilePlatform) await checkMobileUpdate()
    return
  }

  phase.value = 'checking'
  errorMessage.value = null
  try {
    const update = await invoke<DesktopUpdateInfo | null>('check_desktop_update')
    if (update) {
      hasPendingUpdate = true
      availableVersion.value = update.version
      currentVersion.value = update.current_version
      releaseNotes.value = update.body ?? null
      bannerDismissed.value = false
      phase.value = 'available'
    } else {
      hasPendingUpdate = false
      availableVersion.value = null
      phase.value = opts.silent ? 'idle' : 'uptodate'
    }
  } catch (e) {
    // A silent launch check must fail closed — no update is available if we
    // cannot reach or verify the endpoint, and the user sees nothing.
    console.warn('[update] check failed:', e)
    if (opts.silent) {
      phase.value = 'idle'
    } else {
      errorMessage.value = messageOf(e)
      phase.value = 'error'
    }
  }
}

/**
 * Download the pending update (verified by Rust against minisign and both
 * detached SLH-DSA-SHA2-192s signatures) and install it, then relaunch into the
 * new version.
 */
async function downloadAndInstall(): Promise<void> {
  if (!hasPendingUpdate || phase.value === 'downloading') return

  phase.value = 'downloading'
  downloadProgress.value = null
  errorMessage.value = null

  let total = 0
  let received = 0
  let unlisten: UnlistenFn | null = null
  try {
    unlisten = await listen<DesktopUpdateProgressEvent>(UPDATE_PROGRESS_EVENT, ({ payload }) => {
      switch (payload.event) {
        case 'started':
          total = payload.content_length ?? 0
          received = 0
          downloadProgress.value = total > 0 ? 0 : null
          break
        case 'progress':
          received += payload.chunk_length
          if (total > 0) downloadProgress.value = Math.min(1, received / total)
          break
        case 'finished':
          downloadProgress.value = 1
          break
      }
    })

    await invoke<void>('install_desktop_update')
    hasPendingUpdate = false
    phase.value = 'ready'
    await relaunch()
  } catch (e) {
    console.error('[update] install failed:', e)
    errorMessage.value = messageOf(e)
    phase.value = 'error'
  } finally {
    if (unlisten) unlisten()
  }
}

function dismissBanner(): void {
  bannerDismissed.value = true
}

/** Open the manual-download page (mobile). */
function openManual(): void {
  if (manualUrl.value) window.open(manualUrl.value, '_blank', 'noopener,noreferrer')
}

/** Fire-and-forget silent check for App start-up (desktop self-update + mobile notice). */
export function initUpdateCheck(): void {
  if (!supported() && !isMobilePlatform) return
  void checkForUpdate({ silent: true })
}

export function useAppUpdate() {
  return {
    phase: readonly(phase),
    availableVersion: readonly(availableVersion),
    currentVersion: readonly(currentVersion),
    releaseNotes: readonly(releaseNotes),
    downloadProgress: readonly(downloadProgress),
    errorMessage: readonly(errorMessage),
    bannerDismissed: readonly(bannerDismissed),
    manualOnly: readonly(manualOnly),
    manualUrl: readonly(manualUrl),
    supported,
    checkForUpdate,
    downloadAndInstall,
    dismissBanner,
    openManual,
  }
}
