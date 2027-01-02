<script setup lang="ts">
/**
 * Top-level host for an element that dispatches to a community plugin.
 *
 * Responsibilities:
 *  - Resolve the lesson's plugin (manifest id + oldest accepted version) to
 *    the installed version that plays it, then load that version's manifest
 *    and the plugin's permission grants
 *    referenced by the element.
 *  - Mount `PluginIframe` with the current granted-capability set.
 *  - Present `PermissionPrompt` when the plugin requests a capability.
 *  - Persist state and proxy completion events back to the parent
 *    element registry.
 *
 * Phase 1 scope: interactive plugins. Phase 2 adds graded plugins —
 * when a plugin emits `submit` with a non-null `grader` in its manifest,
 * the host calls `plugin_submit_and_grade` to run the grader inside the
 * deterministic Wasmtime sandbox, persists the reproducibility bundle,
 * and emits `scored-complete` with the resulting score.
 *
 * Hosted attempts (`hosted`): the item belongs to an organisation's hosted
 * service, which grades the submission with the same bundled grader over test
 * cases this device never receives. The host only hands the plugin's
 * submission to the page (`submission`); it grades nothing, stores no plugin
 * state for the item and announces no credential. The plugin's submit stays
 * pending: the page replaces the item once the service has the answer.
 */

import { ref, computed, watch, onMounted, onBeforeUnmount } from 'vue'
import { IRL_REVIEW_PLUGIN_ID } from '@/utils/irlReviewConfig'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { open as openFileDialog } from '@tauri-apps/plugin-dialog'
import { readFile } from '@tauri-apps/plugin-fs'
import { basename } from '@tauri-apps/api/path'
import { listen } from '@tauri-apps/api/event'
import type { UnlistenFn } from '@tauri-apps/api/event'
import { useLocalApi } from '@/composables/useLocalApi'
import { usePluginSafeMode } from '@/composables/usePluginSafeMode'
import { onProfileLocked, useProfiles } from '@/composables/useProfiles'
import { useNetwork, waitsForWifi } from '@/composables/useNetwork'
import { WIFI_RECHECK_MS } from '@/composables/useCourseDownloads'
import { parseDownloadError } from '@/utils/pluginDownload'
import PluginDownloadState, { type DownloadView } from './PluginDownloadState.vue'
import PluginProgressCard from './PluginProgressCard.vue'
import type { PluginProgress } from '@/utils/pluginProgress'
import { announceCredentialsChanged } from '@/composables/credentialEvents'
import PluginIframe from './PluginIframe.vue'
import PermissionPrompt from './PermissionPrompt.vue'
import { AppSpinner, AppAlert, AppButton } from '@/components/ui'
import type { SpeechCheckResult, SpeechPack, SpeechPackProgress } from '@/types'
import type {
  Element,
  ElementProgress,
  IrlAttempt,
  InstalledPlugin,
  IrlSubmission,
  PluginManifest,
  PluginCapability,
  PluginPermissionRecord,
  PluginPermissionScope,
  PluginSettingValues,
} from '@/types'

interface ScoreRecord {
  version: string
  score: number
  details: unknown
  /** Set when the grade is practice only: the lesson is published with its
   *  answers, or ran on an earlier build's screen. */
  practice?: 'screen_updating' | 'lesson' | null
}

const props = defineProps<{
  element: Element
  mode?: 'learn' | 'author' | 'review'
  /** Enrollment the learner is taking this element under. Required for
   *  graded plugins to persist a submission row. */
  enrollmentId?: string | null
  /** Active Sentinel integrity session id. Forwarded to the grader so a
   *  passing graded submission mints an integrity-bound credential. */
  integritySessionId?: string | null
  /** In `review` mode, the id of the submission being reviewed. The plugin's
   *  review UI submits its verdict and the host posts it against this row. */
  reviewSubmissionId?: string | null
  /** A hosted attempt's plugin item: submissions go to the page, nothing is
   *  graded or stored here. */
  hosted?: boolean
  /** Isolated author preview: runs in memory only with zero enrollment,
   *  submission, grade, state, or credential side effects. */
  preview?: boolean
}>()

const emit = defineEmits<{
  (e: 'complete'): void
  (e: 'progress', progress: ElementProgress): void
  (e: 'scored-complete', score: number): void
  (e: 'submission', submission: unknown): void
  (e: 'preview-submit', submission: unknown): void
  (e: 'author-config', json: string): void
}>()

const { t } = useI18n()
const { invoke } = useLocalApi()
const { safeMode, allowPersistentGrants, isPluginBlocked, resolveGrantScope } = usePluginSafeMode()
const profiles = useProfiles()
const { metered, refresh: refreshNetwork } = useNetwork()

/** What `plugin_download_state` reports before the plugin is stored. */
interface DownloadInfo {
  name: string
  /** Bytes still to download; zero when everything is on this device. */
  bytes: number
  /** An earlier build's screen serves while this build's downloads. */
  updating: boolean
}
/** How often an activity that needs a connection tries again. */
const OFFLINE_RETRY_MS = 30_000

const installedPlugin = ref<InstalledPlugin | null>(null)
const manifest = ref<PluginManifest | null>(null)
const permissions = ref<PluginPermissionRecord[]>([])
const loading = ref(true)
// The iframe mounts as soon as the manifest resolves, but the plugin inside
// still has to fetch its assets and run its bootstrap before anything renders.
// Keep a skeleton over the frame until it handshakes (`ready`) so the user
// never sees a blank rectangle.
const pluginReady = ref(false)
/** The plugin's own setup progress (`alex.progress`), shown over the frame. */
const pluginProgress = ref<PluginProgress | null>(null)
const loadError = ref<string | null>(null)
/** Storing the plugin on this device failed (disk full, a write error). Shown
 *  in the activity frame with a retry instead of falling through to the
 *  manifest lookup, which would only report "not installed". */
const installError = ref<string | null>(null)
const refusalReason = ref<string | null>(null)
const permissionError = ref<string | null>(null)
let sessionGeneration = 0
let persistentPolicyGeneration = 0
let unlistenProfileLocked: (() => void) | null = null
/** Shown in the activity's place while its plugin is not on this device. */
const download = ref<{ view: DownloadView; name: string; bytes: number; done: number; needed: number } | null>(null)
/** The learner chose "Download now" on mobile data. */
const downloadAnyway = ref(false)
/** An update to this activity is downloading; the earlier screen runs. */
const updating = ref(false)
let recheckTimer: ReturnType<typeof setInterval> | null = null
let unlistenDownload: UnlistenFn | null = null
/** Non-fatal notice shown alongside a running plugin — currently the
 *  "grading runs on desktop" message on mobile. Unlike `refusalReason` this
 *  does not replace the iframe: the plugin stays usable, only grading is off. */
const gradeNotice = ref<string | null>(null)
// Opaque state the plugin last persisted for this element (e.g. an editor's
// unsubmitted source). Loaded before the iframe mounts so it reaches the
// plugin's `init`; the iframe is keyed on it so a late load still re-inits.
const elementState = ref<unknown>(null)
// The plugin's manifest-declared settings (Settings → Plugins → this plugin),
// defaults filled in. Loaded with the manifest so they reach `init.settings`.
const pluginSettings = ref<PluginSettingValues>({})

// Session-scoped capability grants live in-memory only. Database rows
// are for 'always' grants (persistent across vault sessions).
const sessionGrants = ref<Set<PluginCapability>>(new Set())
const onceGrants = ref<Set<PluginCapability>>(new Set())

interface PendingCapability {
  requestId: number
  name: PluginCapability
  reason: string
}
const pendingCapability = ref<PendingCapability | null>(null)
const inFlightCapability = ref<PendingCapability | null>(null)
// Requests that arrived while a prompt was already open. Instead of
// auto-denying them (which breaks plugins that fire a request per user action,
// e.g. clicking a "Start" button that needs the mic), they queue and are
// resolved after the current decision — auto-granted if the user just granted
// the same capability, otherwise prompted in turn.
const pendingQueue = ref<PendingCapability[]>([])

const iframeRef = ref<InstanceType<typeof PluginIframe> | null>(null)

/** The activity is graded here, so an update in progress makes it practice. */
const gradesForCredential = computed(
  () => !props.hosted && !!manifest.value?.grader && (manifest.value?.kinds ?? []).includes('graded'),
)

/** The plugin the lesson names, and the oldest version it accepts. */
const pluginId = computed(() => props.element.plugin_id ?? '')
const minVersion = computed(() => props.element.plugin_min_version ?? '')
/** The installed version that plays the lesson (`plugin_resolve`): its
 *  manifest, settings and files. Grants and saved state follow `pluginId`. */
const pluginCid = ref('')

const durableReview = computed(() => pluginId.value === IRL_REVIEW_PLUGIN_ID &&
  !props.hosted && !props.preview && (props.mode ?? 'learn') === 'learn')
let legacyAttempt: IrlAttempt | undefined
const attemptIds = new Set<string>()
let reviewRefresh = 0

async function loadAttemptHistory() {
  if (!props.enrollmentId) return []
  const attempts = await invoke<IrlAttempt[]>('irl_attempt_history', {
    enrollmentId: props.enrollmentId, elementId: props.element.id,
  })
  for (const attempt of attempts) attemptIds.add(attempt.id)
  return attempts
}

function activityAttemptId(id: unknown): string {
  if (typeof id !== 'string' || !attemptIds.has(id)) throw new Error('Refresh the attempt history first')
  return id
}

/** Parsed `content_inline` JSON passed to the iframe in `init`. Plugins
 *  see this as `msg.payload.content` and use it to configure their UI
 *  (e.g. Music Reviews reads its target-notes sequence here).
 *
 *  Security: the top-level `grader_private` key is stripped before the content
 *  reaches the sandboxed iframe. Graded plugins (e.g. the code editors) put
 *  hidden test expectations there; the learner can read anything the iframe
 *  receives, but the deterministic grader still gets the full content because
 *  `submitElement` passes the raw `content_inline` to `plugin_submit_and_grade`. */
const publishedConfig = ref<string | null>(null)
let frozenAttemptNumber: number | null = null

async function readEnrolledConfig(): Promise<string | null> {
  const cid = await invoke<string | null>('irl_enrolled_config_cid', {
    enrollmentId: props.enrollmentId, elementId: props.element.id,
  })
  if (!cid) return null
  if (!/^[0-9a-f]{64}$/.test(cid)) throw new Error('Invalid enrolled configuration hash')
  return invoke<string>('content_resolve_text', { identifier: cid, maxBytes: 2_000_000 })
}

const elementContent = computed<unknown>(() => {
  const raw = pluginId.value === IRL_REVIEW_PLUGIN_ID
    ? publishedConfig.value ?? props.element.content_inline
    : props.element.content_inline ?? publishedConfig.value
  if (!raw) return null
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    return raw
  }
  if (parsed && typeof parsed === 'object' && !Array.isArray(parsed) && 'grader_private' in parsed) {
    const clone = { ...(parsed as Record<string, unknown>) }
    delete clone.grader_private
    return clone
  }
  return parsed
})

function submissionPrompt(): string | null {
  const content = elementContent.value
  if (typeof content === 'string') return content
  if (content && typeof content === 'object') {
    if ('prompt' in content && typeof content.prompt === 'string') return content.prompt
    if ('instructions' in content && typeof content.instructions === 'string') return content.instructions
  }
  return null
}

/** Capabilities the mounted version may use. Grants are stored per plugin
 *  and capability, so consent carries to a newer version; only what this
 *  version's manifest declares counts, so a version that drops a capability
 *  cannot use an old grant for it, and one that adds a capability is asked. */
const grantedCapabilities = computed<PluginCapability[]>(() => {
  if (refusalReason.value) return []
  if (installedPlugin.value && (!installedPlugin.value.enabled || isPluginBlocked(installedPlugin.value))) {
    return []
  }
  const declared = new Set(manifest.value?.capabilities ?? [])
  const granted = new Set<PluginCapability>()
  for (const p of permissions.value) {
    if (p.scope === 'always') granted.add(p.capability)
  }
  for (const c of sessionGrants.value) granted.add(c)
  for (const c of onceGrants.value) granted.add(c)
  return Array.from(granted).filter((c) => declared.has(c))
})

function cancelPendingCapabilities() {
  const toCancel: PendingCapability[] = []
  if (inFlightCapability.value) {
    toCancel.push(inFlightCapability.value)
    inFlightCapability.value = null
  }
  if (pendingCapability.value) {
    toCancel.push(pendingCapability.value)
    pendingCapability.value = null
  }
  if (pendingQueue.value.length > 0) {
    toCancel.push(...pendingQueue.value)
    pendingQueue.value = []
  }
  for (const req of toCancel) {
    iframeRef.value?.resolveCapabilityRequest(req.requestId, false)
  }
}

function revokeActiveRuntimeAccess() {
  const declared = new Set(manifest.value?.capabilities ?? [])
  const active = new Set<PluginCapability>()
  for (const p of permissions.value) {
    if (p.scope === 'always' && declared.has(p.capability)) active.add(p.capability)
  }
  for (const c of sessionGrants.value) {
    if (declared.has(c)) active.add(c)
  }
  for (const c of onceGrants.value) {
    if (declared.has(c)) active.add(c)
  }
  for (const cap of active) {
    iframeRef.value?.sendCapabilityRevoked(cap)
  }
  if (sessionGrants.value.size > 0) sessionGrants.value = new Set()
  if (onceGrants.value.size > 0) onceGrants.value = new Set()
  endMediaGrants()
}

/** Whether media grants were ended or changed since a sync began. */
let mediaGrantTurn = 0

function endMediaGrants() {
  mediaGrantTurn += 1
  void Promise.resolve(invoke('plugin_clear_media_grants')).catch(() => {})
}

/**
 * Ends what was granted and records the current grants. They are stored under
 * the generation the clearing gives, so a grant that arrives after a later
 * clearing is not stored. An earlier plugin's teardown may be that later
 * clearing; then it is tried again.
 */
async function syncMediaGrants() {
  const turn = ++mediaGrantTurn
  const camera = grantedCapabilities.value.includes('camera')
  const microphone = grantedCapabilities.value.includes('microphone')
  const grant = { camera, microphone, pluginId: pluginId.value, pluginCid: pluginCid.value }
  try {
    for (let tries = 0; tries < 3; tries += 1) {
      const generation = await invoke<number>('plugin_clear_media_grants')
      if (turn !== mediaGrantTurn || (!camera && !microphone) || refusalReason.value !== null) return
      if (await invoke<boolean>('plugin_set_media_grants', { generation, ...grant })) return
      if (turn !== mediaGrantTurn) return
    }
  } catch (e) {
    // Non-fatal: the platform denies without a grant, so a failure here costs
    // a working camera rather than opening one.
    if (turn === mediaGrantTurn) console.warn('[PluginHost] could not sync media grants', e)
  }
}

function pauseForSafeMode() {
  sessionGeneration += 1
  cancelPendingCapabilities()
  revokeActiveRuntimeAccess()
  pluginReady.value = false
  pluginProgress.value = null
  permissionError.value = null
  refusalReason.value = t('plugins.safeMode.hostBlocked')
}

function resetForProfileChange() {
  sessionGeneration += 1
  persistentPolicyGeneration += 1
  stopRecheck()
  unlistenDownload?.()
  unlistenDownload = null
  cancelPendingCapabilities()
  revokeActiveRuntimeAccess()
  installedPlugin.value = null
  manifest.value = null
  permissions.value = []
  pluginCid.value = ''
  pluginReady.value = false
  pluginProgress.value = null
  permissionError.value = null
  refusalReason.value = null
  loadError.value = null
  installError.value = null
  download.value = null
}

// When granting a `once` capability we also need to actually emit it
// to the iframe for this single render. We clear it on teardown.

onMounted(() => {
  unlistenProfileLocked = onProfileLocked(resetForProfileChange)
  void invoke('frontend_log', { message: `[PluginHost] onMounted pluginId=${pluginId.value || '<empty>'} elementId=${props.element.id}` })
  void load()
})

function stopRecheck() {
  if (recheckTimer) clearInterval(recheckTimer)
  recheckTimer = null
  window.removeEventListener('online', onOnline)
}

function onOnline() {
  void load()
}

/** Waiting for Wi-Fi: start by itself once the connection is unmetered.
 *  Needing a connection or waiting for a source: try again when the device
 *  comes online or on the next retry tick. */
function recheckWhile(view: 'wifi' | 'offline' | 'unavailable') {
  stopRecheck()
  if (view === 'wifi') {
    recheckTimer = setInterval(async () => {
      if (!(await refreshNetwork())) void load()
    }, WIFI_RECHECK_MS)
  } else {
    window.addEventListener('online', onOnline)
    recheckTimer = setInterval(() => void load(), OFFLINE_RETRY_MS)
  }
}

function downloadNow() {
  downloadAnyway.value = true
  void load()
}

/** Store the plugin on this device, showing the download states on the way.
 *  Returns whether the activity can go on to mount. */
async function store(): Promise<boolean> {
  const lesson = { pluginId: pluginId.value, minVersion: minVersion.value }
  const info = await invoke<DownloadInfo | null>('plugin_download_state', lesson).catch(() => null)
  updating.value = info?.updating ?? false
  const name = info?.name ?? pluginId.value
  const bytes = info?.bytes ?? 0
  if (bytes > 0) {
    if (!downloadAnyway.value && waitsForWifi(bytes, await refreshNetwork())) {
      download.value = { view: 'wifi', name, bytes, done: 0, needed: 0 }
      recheckWhile('wifi')
      return false
    }
    download.value = { view: 'downloading', name, bytes, done: 0, needed: 0 }
    unlistenDownload = await listen<{ plugin_id: string; done: number; total: number }>(
      'plugin-download-progress',
      (event) => {
        if (event.payload.plugin_id !== pluginId.value || download.value?.view !== 'downloading') return
        download.value = { ...download.value, done: event.payload.done, bytes: event.payload.total || bytes }
      },
    ).catch(() => null)
  }
  // A plugin is stored on this device the first time one of its activities
  // opens. A plugin the app does not ship resolves `false` and fails below as
  // not installed. Short of space or of a source, the activity says so and
  // tries again; any other failed write is shown with a retry.
  try {
    await invoke<boolean>('plugin_ensure_installed', lesson)
  } catch (e) {
    const failure = parseDownloadError(e)
    if (failure?.kind === 'need-space') {
      download.value = { view: 'space', name, bytes, done: 0, needed: failure.needed }
    } else if (failure?.kind === 'unavailable') {
      const view = navigator.onLine === false ? 'offline' : 'unavailable'
      download.value = { view, name, bytes, done: 0, needed: 0 }
      if (view === 'offline') recheckWhile(view)
    } else {
      download.value = null
      installError.value = t('plugins.host.installFailed', { error: String(e) })
    }
    return false
  } finally {
    unlistenDownload?.()
    unlistenDownload = null
  }
  download.value = null
  return true
}

async function load() {
  const gen = ++sessionGeneration
  stopRecheck()
  loading.value = true
  pluginReady.value = false
  pluginProgress.value = null
  loadError.value = null
  installError.value = null
  refusalReason.value = null
  permissionError.value = null
  installedPlugin.value = null
  if (!pluginId.value || !minVersion.value) {
    loadError.value = t('plugins.host.noCid')
    loading.value = false
    return
  }
  if (!(await store())) {
    if (gen === sessionGeneration) loading.value = false
    return
  }
  if (gen !== sessionGeneration) return
  try {
    const installed = await invoke<InstalledPlugin | null>('plugin_resolve', {
      pluginId: pluginId.value,
      minVersion: minVersion.value,
    })
    if (gen !== sessionGeneration) return
    if (!installed) throw new Error(`${pluginId.value} ${minVersion.value} is not installed`)
    installedPlugin.value = installed
    pluginCid.value = installed.plugin_cid
    const [m, perms, savedState, settings] = await Promise.all([
      invoke<PluginManifest>('plugin_get_manifest', { pluginCid: pluginCid.value }),
      invoke<PluginPermissionRecord[]>('plugin_list_permissions', { pluginId: pluginId.value }),
      props.hosted || props.preview || props.mode === 'author'
        ? Promise.resolve(null)
        : invoke<string | null>('plugin_load_element_state', { elementId: props.element.id }).catch(
          () => null,
        ),
      invoke<PluginSettingValues>('plugin_get_settings', { pluginCid: pluginCid.value }).catch(
        () => ({}) as PluginSettingValues,
      ),
    ])
    if (gen !== sessionGeneration) return
    pluginSettings.value = settings ?? {}
    if (savedState) {
      try {
        elementState.value = JSON.parse(savedState)
      } catch {
        // Corrupt/legacy blob — ignore and start fresh.
      }
    }
    if (!installed.enabled) {
      refusalReason.value = t('plugins.host.disabled')
      manifest.value = m
      permissions.value = perms
      endMediaGrants()
      return
    }
    if (isPluginBlocked(installed)) {
      refusalReason.value = t('plugins.safeMode.hostBlocked')
      manifest.value = m
      permissions.value = perms
      endMediaGrants()
      return
    }
    let configHash: string | null | undefined
    frozenAttemptNumber = null
    if (durableReview.value && props.enrollmentId) {
      const [latest] = await loadAttemptHistory()
      if (gen !== sessionGeneration) return
      legacyAttempt = latest
      if (latest && (!latest.submitted_at || latest.config.max_attempts === latest.number)) {
        frozenAttemptNumber = latest.number
        publishedConfig.value = JSON.stringify(latest.config)
      } else {
        try {
          publishedConfig.value = await readEnrolledConfig()
          if (gen !== sessionGeneration) return
        } catch (error) {
          if (gen !== sessionGeneration) return
          if (!latest) throw error
          frozenAttemptNumber = latest.number
          publishedConfig.value = JSON.stringify(latest.config)
        }
      }
    } else {
      if (!durableReview.value && !props.element.content_inline) configHash = props.element.content_cid
      else if (durableReview.value) configHash = props.element.plugin_config_cid
      if (configHash) {
        if (!/^[0-9a-f]{64}$/.test(configHash)) throw new Error('Invalid lesson content hash')
        publishedConfig.value = await invoke<string>('content_resolve_text', { identifier: configHash, maxBytes: 2_000_000 })
        if (gen !== sessionGeneration) return
      }
    }
    manifest.value = m
    permissions.value = perms

    // Phase 2 supports both interactive and graded plugins. Refuse only
    // if the plugin declares no kinds at all (manifest validation should
    // have already caught that, but defense in depth).
    if (m.kinds.length === 0) {
      refusalReason.value = t('plugins.host.noKinds')
    } else if (m.kinds.includes('graded') && !m.kinds.includes('interactive') && !m.grader) {
      refusalReason.value = t('plugins.host.noGrader')
    }
  } catch (e) {
    if (gen === sessionGeneration) {
      loadError.value = t('plugins.host.loadFailed', { error: String(e) })
    }
  } finally {
    if (gen === sessionGeneration) {
      loading.value = false
    }
  }
}

watch(
  safeMode,
  (enabled) => {
    if (enabled) {
      // Safe mode always blocks new capability grants, including on built-ins.
      cancelPendingCapabilities()
      if (installedPlugin.value && isPluginBlocked(installedPlugin.value)) {
        pauseForSafeMode()
      }
    } else if (
      refusalReason.value === t('plugins.safeMode.hostBlocked') &&
      installedPlugin.value?.enabled
    ) {
      refusalReason.value = null
      void load()
    }
  },
  { flush: 'sync' },
)

watch(
  allowPersistentGrants,
  (allowed) => {
    if (!allowed) {
      persistentPolicyGeneration += 1
      if (inFlightCapability.value) {
        const req = inFlightCapability.value
        inFlightCapability.value = null
        iframeRef.value?.resolveCapabilityRequest(req.requestId, false)
        drainCapabilityQueue()
      }
    }
  },
  { flush: 'sync' },
)

watch(
  [profiles.activeProfileId, profiles.isLockBlocked],
  ([nextId, locked], [prevId]) => {
    if (locked || nextId !== prevId) {
      resetForProfileChange()
    }
  },
  { flush: 'sync' },
)

// Mirror the granted media capabilities into the platform layer.
//
// On macOS and iOS, WKWebView asks the app's UIDelegate whether a frame may
// use the camera or microphone, and that delegate cannot see this component's
// state. It answers from what is recorded here, and denies without it.
watch([grantedCapabilities, pluginCid, safeMode], () => syncMediaGrants(), { immediate: true })

onBeforeUnmount(() => {
  sessionGeneration += 1
  unlistenProfileLocked?.()
  unlistenProfileLocked = null
  stopRecheck()
  unlistenDownload?.()
  // Once-grants do not persist beyond a single plugin mount.
  onceGrants.value = new Set()
  cancelPendingCapabilities()
  // Consent given to this plugin must not be inherited by the next one.
  endMediaGrants()
})

// Proxy plugin events back to the element registry.
function onReady(declared: string[]) {
  // The plugin has shown us which capabilities it actually intends to
  // use. Clear any stale setup progress left over from an earlier mount
  // (e.g. when granting camera/microphone remounts the iframe).
  pluginReady.value = true
  pluginProgress.value = null
  console.debug('[alex] plugin ready', pluginCid.value, declared)
}

function onRequestCapability(requestId: number, name: PluginCapability, reason: string) {
  if (
    safeMode.value ||
    refusalReason.value !== null ||
    (installedPlugin.value && isPluginBlocked(installedPlugin.value))
  ) {
    iframeRef.value?.resolveCapabilityRequest(requestId, false)
    return
  }
  // The manifest is the consent boundary: an undeclared capability is refused
  // without a prompt.
  if (!(manifest.value?.capabilities ?? []).includes(name)) {
    iframeRef.value?.resolveCapabilityRequest(requestId, false)
    return
  }
  // Already granted (always / session / once for this mount)? Auto-resolve
  // without re-prompting the user — the consent has been recorded.
  if (grantedCapabilities.value.includes(name)) {
    iframeRef.value?.resolveCapabilityRequest(requestId, true)
    iframeRef.value?.sendCapabilityGranted(name, 'session')
    return
  }
  // A prompt is already open or a grant write is in flight — queue this
  // request instead of denying it, so a plugin that requests the capability
  // again (e.g. a second Start click) isn't spuriously rejected. It resolves
  // when the current decision settles.
  if (pendingCapability.value || inFlightCapability.value) {
    pendingQueue.value.push({ requestId, name, reason })
    return
  }
  pendingCapability.value = { requestId, name, reason }
}

/** After a decision, resolve any queued requests: auto-grant ones the user just
 *  allowed, and promote the next still-ungranted request to the active prompt. */
function drainCapabilityQueue() {
  if (
    safeMode.value ||
    refusalReason.value !== null ||
    (installedPlugin.value && isPluginBlocked(installedPlugin.value))
  ) {
    const queued = pendingQueue.value
    pendingQueue.value = []
    for (const q of queued) {
      iframeRef.value?.resolveCapabilityRequest(q.requestId, false)
    }
    return
  }
  if (inFlightCapability.value) return
  const still: PendingCapability[] = []
  for (const q of pendingQueue.value) {
    if (grantedCapabilities.value.includes(q.name)) {
      iframeRef.value?.resolveCapabilityRequest(q.requestId, true)
      iframeRef.value?.sendCapabilityGranted(q.name, 'session')
    } else {
      still.push(q)
    }
  }
  pendingQueue.value = still
  if (!pendingCapability.value && still.length > 0) {
    pendingCapability.value = still.shift() ?? null
  }
}

async function onPermissionDecision(decision: 'once' | 'session' | 'always' | 'deny') {
  const pending = pendingCapability.value
  if (!pending) return
  pendingCapability.value = null
  permissionError.value = null

  const iframe = iframeRef.value
  if (!iframe) return

  if (
    decision === 'deny' ||
    safeMode.value ||
    refusalReason.value !== null ||
    (installedPlugin.value && isPluginBlocked(installedPlugin.value))
  ) {
    iframe.resolveCapabilityRequest(pending.requestId, false)
    drainCapabilityQueue()
    return
  }

  const gen = sessionGeneration
  const policyGen = persistentPolicyGeneration
  const targetPluginId = pluginId.value
  const targetPluginCid = pluginCid.value
  const effectiveDecision = resolveGrantScope(decision)

  if (effectiveDecision === 'always') {
    inFlightCapability.value = pending
    try {
      await invoke('plugin_grant_capability', {
        pluginId: targetPluginId,
        capability: pending.name,
        scope: 'always' as PluginPermissionScope,
      })
      if (
        gen !== sessionGeneration ||
        policyGen !== persistentPolicyGeneration ||
        safeMode.value ||
        !allowPersistentGrants.value ||
        targetPluginId !== pluginId.value ||
        targetPluginCid !== pluginCid.value
      ) {
        return
      }
      // Reload permissions so the granted-capability computed updates.
      const updated = await invoke<PluginPermissionRecord[]>('plugin_list_permissions', {
        pluginId: targetPluginId,
      })
      if (
        gen !== sessionGeneration ||
        policyGen !== persistentPolicyGeneration ||
        safeMode.value ||
        !allowPersistentGrants.value ||
        targetPluginId !== pluginId.value ||
        targetPluginCid !== pluginCid.value
      ) {
        return
      }
      permissions.value = updated
    } catch (e) {
      console.error('[alex] failed to persist capability grant', e)
      if (
        gen === sessionGeneration &&
        policyGen === persistentPolicyGeneration &&
        inFlightCapability.value?.requestId === pending.requestId
      ) {
        inFlightCapability.value = null
        permissionError.value = t('plugins.safeMode.grantPersistFailed', { error: String(e) })
        iframeRef.value?.resolveCapabilityRequest(pending.requestId, false)
        drainCapabilityQueue()
      }
      return
    } finally {
      if (inFlightCapability.value?.requestId === pending.requestId) {
        inFlightCapability.value = null
      }
    }
  } else if (effectiveDecision === 'session') {
    if (gen !== sessionGeneration || safeMode.value) return
    sessionGrants.value = new Set([...sessionGrants.value, pending.name])
  } else if (effectiveDecision === 'once') {
    if (gen !== sessionGeneration || safeMode.value) return
    onceGrants.value = new Set([...onceGrants.value, pending.name])
  }

  if (gen !== sessionGeneration || safeMode.value || refusalReason.value !== null) return

  iframeRef.value?.resolveCapabilityRequest(pending.requestId, true)
  iframeRef.value?.sendCapabilityGranted(pending.name, effectiveDecision)
  drainCapabilityQueue()
}

/**
 * Open the host's native file picker on the plugin's behalf. The sandboxed
 * iframe can't present one itself; the user's file selection is its own consent
 * (no capability grant needed). Reads the chosen files and returns their bytes
 * to the plugin over the port.
 */
async function onPickFiles(requestId: number, options: unknown) {
  const iframe = iframeRef.value
  if (!iframe) return
  const gen = sessionGeneration
  const opts = (options ?? {}) as { multiple?: boolean; accept?: string[] }
  try {
    const selection = await openFileDialog({
      multiple: opts.multiple ?? true,
      directory: false,
    })
    if (gen !== sessionGeneration) return
    const paths = selection == null ? [] : Array.isArray(selection) ? selection : [selection]
    const files = await Promise.all(
      paths.map(async (p) => {
        const data = await readFile(p)
        // Android document providers expose the display name separately from the opaque URI.
        const pathOrName = p.startsWith('content://') ? await basename(p).catch(() => '') : p
        const name = pathOrName.split(/[\\/]/).pop() || 'attachment'
        return { name, size: data.byteLength, data }
      }),
    )
    if (gen !== sessionGeneration) return
    iframe.resolvePickFiles(requestId, { files })
  } catch (e) {
    if (gen !== sessionGeneration) return
    iframe.resolvePickFiles(requestId, { files: [] }, String(e))
  }
}

function onPersistState(blob: unknown) {
  // Durably persist the plugin's opaque per-element state so unsubmitted work
  // (e.g. a code editor's source) survives navigating away and restarting
  // the app. Best-effort + fire-and-forget: a failed save must not disrupt the
  // plugin. Reloaded into the plugin's `init` payload on next mount.
  if (props.mode === 'author') return
  elementState.value = blob
  // A hosted or isolated-preview item's work stays in memory: nothing about it is stored here.
  if (props.hosted || props.preview) return
  void invoke('plugin_save_element_state', {
    elementId: props.element.id,
    pluginId: pluginId.value,
    stateJson: JSON.stringify(blob),
  }).catch((e) => console.debug('[alex] persist_state save failed', e))
}

const router = useRouter()

/** `speech_check` payload: `{ lang, text, pcm16_b64 }`, all non-empty strings. */
function speechCheckArgs(payload: unknown): { lang: string; text: string; pcm16B64: string } | null {
  if (!payload || typeof payload !== 'object') return null
  const { lang, text, pcm16_b64: pcm } = payload as Record<string, unknown>
  if (typeof lang !== 'string' || typeof text !== 'string' || typeof pcm !== 'string') return null
  if (!lang || !text.trim() || !pcm) return null
  return { lang, text, pcm16B64: pcm }
}

function requestedSpeechLang(payload: unknown): string {
  if (payload && typeof payload === 'object') {
    const raw = (payload as Record<string, unknown>).lang
    if (typeof raw === 'string' && raw.trim()) return raw.trim().toLowerCase()
  }
  return 'en'
}

function matchSpeechPack(packs: SpeechPack[], lang: string): SpeechPack | null {
  const code = lang.toLowerCase()
  const base = code.split('-')[0] ?? code
  return (
    packs.find(p => p.lang.toLowerCase() === code && !p.upgrades)
    ?? packs.find(p => p.lang.toLowerCase() === base && !p.upgrades)
    ?? packs.find(p => p.lang.toLowerCase() === code)
    ?? null
  )
}

let unlistenSpeechPack: UnlistenFn | null = null
onBeforeUnmount(() => {
  if (unlistenSpeechPack) {
    unlistenSpeechPack()
    unlistenSpeechPack = null
  }
})

async function onEmitEvent(requestId: number, type: string, payload: unknown) {
  if (type === 'author_config') {
    if (props.mode !== 'author' || !manifest.value?.authoring || !payload || typeof payload !== 'object') {
      iframeRef.value?.resolveEvent(requestId, null, 'Author configuration unavailable')
      return
    }
    // An authored configuration is published by hash for anyone to read.
    if ('grader_private' in payload) {
      iframeRef.value?.resolveEvent(requestId, null, 'Lesson configuration is public and cannot hold grader_private')
      return
    }
    const json = JSON.stringify(payload)
    if (new TextEncoder().encode(json).length > 2_000_000) {
      iframeRef.value?.resolveEvent(requestId, null, 'Lesson configuration is too large')
      return
    }
    emit('author-config', json)
    iframeRef.value?.resolveEvent(requestId, null)
    return
  }
  if (type === 'debug_log') {
    const msg = (payload as { msg?: string } | null)?.msg ?? ''
    void invoke('frontend_log', { message: `[plugin:${manifest.value?.name}] ${msg}` })
    iframeRef.value?.resolveEvent(requestId, null)
    return
  }
  // Special-cased events the plugin awaits a real response from.
  if (durableReview.value && ['irl_start', 'irl_request_replacement', 'irl_read_attachment'].includes(type)) {
    try {
      if (!props.enrollmentId) throw new Error('Enroll in this course to start an attempt')
      const data = (payload ?? {}) as Record<string, unknown>
      let result: unknown
      if (type === 'irl_start') {
        // A frozen attempt can be reopened offline. A new revision must bind to
        // the exact bytes in the enrollment's signed course document.
        const terms = frozenAttemptNumber !== null && typeof data.number === 'number' && data.number > frozenAttemptNumber
          ? await readEnrolledConfig() : publishedConfig.value
        const attempt = await invoke<IrlAttempt>('irl_start_attempt', {
          enrollmentId: props.enrollmentId, elementId: props.element.id, number: data.number,
          publishedConfig: terms, pluginCid: pluginCid.value,
        })
        attemptIds.add(attempt.id)
        result = attempt
      } else {
        const attemptId = activityAttemptId(data.attempt_id)
        result = type === 'irl_request_replacement'
          ? await invoke<IrlAttempt>('irl_request_replacement', { attemptId })
          : await invoke<string>('irl_read_attachment', { attemptId, revision: data.revision, position: data.position })
      }
      iframeRef.value?.resolveEvent(requestId, result)
    } catch (e) {
      iframeRef.value?.resolveEvent(requestId, null, String(e))
    }
    return
  }
  if (type === 'irl_refresh') {
    if (props.preview) {
      iframeRef.value?.resolveEvent(requestId, { submissions: [] })
      return
    }
    const refresh = ++reviewRefresh
    try {
      const submissions = await invoke<IrlSubmission[]>('irl_list_my_submissions', {
        pluginId: pluginId.value,
      })
      if (durableReview.value) {
        const [attempts, progress] = await Promise.all([
          loadAttemptHistory(), invoke<ElementProgress[]>('get_progress', { enrollmentId: props.enrollmentId }),
        ])
        const activity = progress.find(row => row.element_id === props.element.id && row.enrollment_id === props.enrollmentId)
        if (activity && refresh === reviewRefresh) emit('progress', activity)
        iframeRef.value?.resolveEvent(requestId, {
          attempts, progress: activity ? { status: activity.status } : null, submissions: submissions.filter(row => row.element_id === props.element.id && row.enrollment_id === props.enrollmentId),
        })
      } else {
        iframeRef.value?.resolveEvent(requestId, { submissions })
      }
    } catch (e) {
      iframeRef.value?.resolveEvent(requestId, null, String(e))
    }
    return
  }
  // On-device pronunciation check (src-tauri/src/speech). Gated on the
  // plugin's ml_inference grant; a missing language pack fails with an error
  // starting `speech_pack_missing:` that the plugin keys on.
  if (type === 'speech_check') {
    if (!grantedCapabilities.value.includes('ml_inference')) {
      iframeRef.value?.resolveEvent(requestId, null, 'ml_inference not granted')
      return
    }
    const args = speechCheckArgs(payload)
    if (!args) {
      iframeRef.value?.resolveEvent(requestId, null, 'speech_check needs { lang, text, pcm16_b64 }')
      return
    }
    try {
      const result = await invoke<SpeechCheckResult>('speech_check', args)
      iframeRef.value?.resolveEvent(requestId, result)
    } catch (e) {
      iframeRef.value?.resolveEvent(requestId, null, String(e))
    }
    return
  }
  if (type === 'speech_pack_status') {
    const lang = requestedSpeechLang(payload)
    try {
      const packs = await invoke<SpeechPack[]>('speech_packs_list')
      iframeRef.value?.resolveEvent(requestId, {
        pack: matchSpeechPack(packs, lang),
        metered: metered.value,
      })
    } catch (e) {
      iframeRef.value?.resolveEvent(requestId, null, String(e))
    }
    return
  }
  if (type === 'speech_pack_install') {
    const lang = requestedSpeechLang(payload)
    if (unlistenSpeechPack) {
      unlistenSpeechPack()
      unlistenSpeechPack = null
    }
    try {
      unlistenSpeechPack = await listen<SpeechPackProgress>('speech-pack-progress', (event) => {
        const p = event.payload
        if (!p || typeof p.downloaded !== 'number' || typeof p.total !== 'number') return
        const pLang = typeof p.lang === 'string' ? p.lang.toLowerCase() : ''
        if (!pLang || pLang === lang || pLang.split('-')[0] === lang.split('-')[0]) {
          iframeRef.value?.sendSpeechPackProgress(p)
        }
      })
      const packs = await invoke<SpeechPack[]>('speech_pack_install', { lang })
      iframeRef.value?.resolveEvent(requestId, {
        pack: matchSpeechPack(packs, lang),
      })
    } catch (e) {
      iframeRef.value?.resolveEvent(requestId, null, String(e))
    } finally {
      if (unlistenSpeechPack) {
        unlistenSpeechPack()
        unlistenSpeechPack = null
      }
    }
    return
  }
  if (type === 'open_plugin_settings') {
    iframeRef.value?.resolveEvent(requestId, null)
    if (pluginCid.value) {
      void router.push(`/settings/plugins/${encodeURIComponent(pluginCid.value)}`)
    }
    return
  }
  // Fire-and-forget event (e.g. note_correct/note_wrong telemetry). Resolve it
  // so the plugin's emitEvent promise settles — the iframe no longer sends a
  // default response of its own.
  console.debug('[alex] plugin event', type, payload)
  iframeRef.value?.resolveEvent(requestId, null)
}

async function onSubmit(requestId: number, submission: unknown, metadata: unknown) {
  const m = manifest.value
  if (!m) {
    iframeRef.value?.resolveSubmit(requestId, null, 'manifest unavailable')
    return
  }

  if (props.mode === 'author') {
    iframeRef.value?.resolveSubmit(requestId, null, 'Submissions are unavailable in author mode')
    return
  }

  const meta = (metadata as Record<string, unknown> | null) ?? null

  // Hosted attempt — the service grades. Left pending: the page moves on to
  // the next item once the service has the answer.
  if (props.hosted) {
    emit('submission', submission ?? {})
    return
  }

  // Isolated composer preview — capture in-memory only with zero DB/grade/credential writes.
  if (props.preview) {
    emit('preview-submit', submission ?? {})
    iframeRef.value?.resolveSubmit(requestId, { submission_id: 'preview-sample', preview: true })
    return
  }

  // Review mode — the instructor's review UI is posting its verdict for the
  // submission being reviewed. Route to the generalized review-post IPC.
  if (props.mode === 'review') {
    if (!props.reviewSubmissionId) {
      iframeRef.value?.resolveSubmit(requestId, null, 'no submission to review')
      return
    }
    const sub = (submission as Record<string, unknown> | null) ?? {}
    const pick = <T,>(key: string): T | undefined =>
      (meta?.[key] as T | undefined) ?? (sub[key] as T | undefined)
    const score = pick<number>('score')
    if (typeof score !== 'number' || !isFinite(score)) {
      iframeRef.value?.resolveSubmit(requestId, null, 'review is missing a numeric score')
      return
    }
    const feedback = pick<string>('feedback') ?? ''
    const skillRatings = pick<Record<string, number>>('skill_ratings') ?? {}
    try {
      await invoke('irl_post_review', {
        submissionId: props.reviewSubmissionId,
        score,
        feedback,
        skillRatingsJson: JSON.stringify(skillRatings),
      })
      iframeRef.value?.resolveSubmit(requestId, { reviewed: true })
      emit('complete')
    } catch (e) {
      iframeRef.value?.resolveSubmit(requestId, null, String(e))
    }
    return
  }

  if (durableReview.value) {
    try {
      const legacy = m.id === IRL_REVIEW_PLUGIN_ID && m.version === '0.1.0' && meta?.type === 'irl_review'
      if (legacy && !legacyAttempt) {
        legacyAttempt = await invoke<IrlAttempt>('irl_start_attempt', {
          enrollmentId: props.enrollmentId, elementId: props.element.id, number: 1,
          publishedConfig: publishedConfig.value, pluginCid: pluginCid.value,
        })
      }
      const attemptId = legacy && legacyAttempt ? legacyAttempt.id : activityAttemptId(meta?.attempt_id)
      const revision = legacy ? 1 : meta?.revision
      const payload = (submission ?? {}) as Record<string, unknown>
      const result = await invoke<{ attempt: IrlAttempt; progress: ElementProgress }>('irl_save_evidence', {
        attemptId, revision, confirmLate: !legacy && meta?.confirm_late === true,
        evidence: { files: payload.files, comment: payload.comment ?? '', skills: meta?.skills ?? [] },
      })
      emit('progress', result.progress)
      const receipt = result.attempt.revisions.find(r => r.number === revision)?.receipt
      iframeRef.value?.resolveSubmit(requestId, { submission_id: attemptId, receipt, attempt: result.attempt })
    } catch (e) {
      iframeRef.value?.resolveSubmit(requestId, null, String(e))
    }
    return
  }

  // Learner submit → instructor inbox, for any plugin that declares the
  // `instructor_review` capability (the IRL Review plugin's `type:'irl_review'`
  // metadata is still honoured for backward compatibility).
  const isReviewSubmit =
    meta?.type === 'irl_review' || (m.capabilities?.includes('instructor_review') ?? false)
  if (isReviewSubmit) {
    const skills = Array.isArray(meta?.skills) ? (meta.skills as unknown[]) : []
    try {
      const submissionId = await invoke<string>('irl_submit_for_review', {
        pluginId: pluginId.value,
        elementId: props.element.id,
        enrollmentId: props.enrollmentId ?? null,
        context: { prompt: submissionPrompt(), plugin_version: m.version },
        submissionJson: JSON.stringify(submission ?? {}),
        skillsJson: JSON.stringify(skills),
      })
      iframeRef.value?.resolveSubmit(requestId, { submission_id: submissionId })
    } catch (e) {
      iframeRef.value?.resolveSubmit(requestId, null, String(e))
    }
    return
  }

  // Graded plugin path — run the WASM grader.
  if (!m.grader) {
    iframeRef.value?.resolveSubmit(requestId, { submission_received: true })
    console.warn('[alex] plugin submitted but manifest has no grader — ignoring')
    return
  }
  if (!props.enrollmentId) {
    iframeRef.value?.resolveSubmit(requestId, null, 'no enrollment')
    iframeRef.value?.sendSubmitAck('', null)
    return
  }

  // A course from another author carries an authored configuration by hash.
  const contentJson = props.element.content_inline ?? publishedConfig.value ?? '{}'
  const submissionJson = JSON.stringify(submission ?? {})

  const gen = sessionGeneration
  try {
    const score = await invoke<ScoreRecord>('plugin_submit_and_grade', {
      pluginId: pluginId.value,
      minVersion: minVersion.value,
      elementId: props.element.id,
      enrollmentId: props.enrollmentId,
      contentJson,
      submissionJson,
      integritySessionId: props.integritySessionId ?? null,
      // Off until a per-submission consent toggle is added: publishing pins the
      // raw submission unencrypted for third-party re-derivation, making it
      // world-readable. Backend defaults to private when this is false/omitted.
      publishEvidence: false,
    })
    if (gen !== sessionGeneration) return
    if (score.practice === 'screen_updating') {
      // Graded on an earlier screen: practice only, so no credential changed.
      // The practice banner says why.
      updating.value = true
      gradeNotice.value = null
    } else {
      gradeNotice.value = null
      // A passing grade issues a credential; the atlas recounts on this event.
      if (!score.practice) announceCredentialsChanged()
    }
    iframeRef.value?.resolveSubmit(requestId, { score: score.score })
    iframeRef.value?.sendSubmitAck(blake3HexHint(), score.score)
    emit('scored-complete', score.score)
  } catch (e) {
    if (gen !== sessionGeneration) return
    // The wasmtime grader is desktop-only, so on mobile the backend answers
    // with a `GraderUnavailable:` marker instead of grading. That's an
    // expected platform limit, not a failure — surface it as a plain notice
    // and hand the plugin a clean reason rather than the raw marker string.
    if (isGraderUnavailable(e)) {
      gradeNotice.value = t('plugins.host.graderUnavailable')
      iframeRef.value?.resolveSubmit(requestId, null, gradeNotice.value)
    } else {
      console.error('[alex] grade failed', e)
      iframeRef.value?.resolveSubmit(requestId, null, String(e))
    }
    iframeRef.value?.sendSubmitAck('', null)
  }
}

/** Marker prefix returned by the mobile stub of `plugin_submit_and_grade`
 *  (see `src-tauri/src/commands/plugins.rs`). Matched as a prefix so the
 *  human-readable tail can change without breaking detection. */
function isGraderUnavailable(e: unknown): boolean {
  return String(e).includes('GraderUnavailable')
}

/** The host computes BLAKE3 of the submission bytes for the persisted row;
 *  the iframe doesn't need the actual CID right now (it's a hint for the
 *  plugin's own UI, e.g. "submission saved as <short cid>"). Phase 3
 *  surfaces the real CID once submissions are pinned in the iroh store. */
function blake3HexHint(): string {
  return ''
}

function onComplete(progress: number, advisoryScore: number | null) {
  if (!durableReview.value && !props.preview && progress >= 1) {
    if (advisoryScore !== null) {
      emit('scored-complete', advisoryScore)
    } else {
      emit('complete')
    }
  }
}

function onProgress(progress: PluginProgress | null) {
  pluginProgress.value = progress
}

function onIframeError(msg: string) {
  console.error('[alex] plugin iframe error:', msg)
}
</script>

<template>
  <div class="plugin-host flex flex-col h-full min-h-0">
    <PluginDownloadState
      v-if="download"
      :state="download.view"
      :name="download.name"
      :bytes="download.bytes"
      :done="download.done"
      :needed="download.needed"
      @download-now="downloadNow"
      @retry="load"
    />

    <div v-else-if="loading" class="flex items-center justify-center p-10">
      <AppSpinner size="lg" :label="$t('plugins.host.loading')" />
    </div>

    <AppAlert v-else-if="installError" variant="error" role="alert">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <span>{{ installError }}</span>
        <AppButton size="sm" variant="outline" data-testid="plugin-install-retry" @click="load">
          {{ $t('common.actions.retry') }}
        </AppButton>
      </div>
    </AppAlert>

    <AppAlert v-else-if="loadError" variant="error">
      {{ loadError }}
    </AppAlert>

    <AppAlert v-else-if="refusalReason" variant="warning">
      {{ refusalReason }}
    </AppAlert>

    <template v-else-if="manifest">
      <!-- Failed capability persistence: never grant silently, surface the error. -->
      <AppAlert
        v-if="permissionError"
        variant="error"
        role="alert"
        data-testid="plugin-permission-error"
        class="mb-3"
      >
        {{ permissionError }}
      </AppAlert>

      <!-- Grading unavailable on this platform. The plugin still runs, so this
           sits above the iframe rather than replacing it. -->
      <AppAlert v-if="gradeNotice" variant="warning" class="mb-3">
        {{ gradeNotice }}
      </AppAlert>

      <!-- An update is downloading while the earlier screen runs. A graded
           activity says its results are practice until it finishes. -->
      <p
        v-if="element.practice"
        class="mb-3 rounded-lg bg-muted px-3 py-2 text-xs text-foreground"
        data-testid="plugin-practice-lesson"
      >
        {{ $t('plugins.host.practiceLesson') }}
      </p>
      <p
        v-else-if="updating && gradesForCredential"
        class="alert alert-warning mb-3 text-xs"
        data-testid="plugin-practice-only"
      >
        {{ $t('plugins.host.download.practiceOnly') }}
      </p>
      <p
        v-else-if="updating"
        class="mb-3 flex items-center gap-2 rounded-lg bg-muted px-3 py-2 text-xs text-foreground"
        data-testid="plugin-updating"
      >
        <span class="ph-update-bar h-1 w-12 shrink-0 overflow-hidden rounded-full bg-border" aria-hidden="true"><i class="ph-update-bar__fill" data-progress /></span>
        <span>{{ $t('plugins.host.download.updating') }}</span>
      </p>

      <div class="relative flex-1 min-h-0 flex flex-col">
        <!-- Skeleton over the frame until the plugin handshakes. -->
        <Transition name="plugin-fade">
          <div
            v-if="!pluginReady"
            class="ph-loading absolute inset-0 z-10 flex flex-col items-center justify-center gap-3 bg-card"
          >
            <div class="ph-loading__orbit" aria-hidden="true">
              <span v-for="dot in 3" :key="dot" class="ph-loading__dot" data-progress />
            </div>
            <p class="text-sm text-muted-foreground">{{ $t('plugins.host.loading') }}</p>
          </div>
        </Transition>
        <PluginIframe
          ref="iframeRef"
          :plugin-cid="pluginCid"
          :entry="manifest.entry"
          :declared-capabilities="manifest.capabilities"
          :granted-capabilities="grantedCapabilities"
          :content="elementContent"
          :state="elementState"
          :durable-review="durableReview"
          :settings="pluginSettings"
          :mode="props.mode ?? 'learn'"
          :element-id="props.element.id"
          class="flex-1 min-h-0"
          @ready="onReady"
          @request-capability="onRequestCapability"
          @persist-state="onPersistState"
          @emit-event="onEmitEvent"
          @submit="onSubmit"
          @complete="onComplete"
          @pick-files="onPickFiles"
          @progress="onProgress"
          @error="onIframeError"
        />
        <div
          v-if="pluginReady && pluginProgress"
          class="pointer-events-none absolute inset-0 z-10 flex items-center justify-center p-4"
          data-testid="plugin-progress-overlay"
        >
          <!-- Floats over the activity without blocking it, so the plugin's
               own controls (Stop, Cancel) stay usable while it works. -->
          <PluginProgressCard v-bind="pluginProgress" />
        </div>
      </div>
    </template>

    <PermissionPrompt
      v-if="pendingCapability && manifest"
      :plugin-name="manifest.name"
      :author-did="manifest.author_did"
      :capability="pendingCapability.name"
      :reason="pendingCapability.reason"
      :allow-persistent="allowPersistentGrants"
      @decide="onPermissionDecision"
    />
  </div>
</template>

<style scoped>
/* Three dots orbiting a point — a calmer, on-brand "plugin is booting" cue
   than a bare spinner, which read as janky mid-load. */
.ph-loading__orbit {
  position: relative;
  width: 2.75rem;
  height: 2.75rem;
}
.ph-loading__dot {
  position: absolute;
  inset: 0;
  margin: auto;
  width: 0.5rem;
  height: 0.5rem;
  border-radius: 9999px;
  background: var(--app-primary);
  animation: ph-orbit 1.1s ease-in-out infinite;
}
.ph-loading__dot:nth-child(2) { animation-delay: -0.37s; }
.ph-loading__dot:nth-child(3) { animation-delay: -0.74s; }

@keyframes ph-orbit {
  0%   { transform: rotate(0deg) translateX(1.05rem) scale(0.6); opacity: 0.35; }
  50%  { transform: rotate(180deg) translateX(1.05rem) scale(1); opacity: 1; }
  100% { transform: rotate(360deg) translateX(1.05rem) scale(0.6); opacity: 0.35; }
}

.plugin-fade-leave-active { transition: opacity var(--transition-base); }
.plugin-fade-leave-to { opacity: 0; }

/* The update banner's bar: a short segment sliding along, since an update's
   progress is not shown in numbers. */
.ph-update-bar {
  position: relative;
}
.ph-update-bar__fill {
  position: absolute;
  inset-block: 0;
  width: 40%;
  border-radius: 9999px;
  background: var(--app-primary);
  animation: ph-slide 1.6s ease-in-out infinite alternate;
}
@keyframes ph-slide {
  from { inset-inline-start: 0; }
  to { inset-inline-start: 60%; }
}

/* Reduced and Off: the shared progress rule (main.css) slows the dots to
   --duration-progress-reduced or holds them still beside the loading text. */
</style>
