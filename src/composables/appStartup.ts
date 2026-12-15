import { readonly, ref } from 'vue'
import type { Router } from 'vue-router'
import { isMobilePlatform } from './usePlatform'
import { useLocalApi } from './useLocalApi'

export const STARTUP_STAGES = [
  'boot',
  'profiles:incompatible',
  'profiles:list',
  'profiles:cleanup',
  'profiles:active',
  'profiles:session',
  'profiles:identity',
  'router:ready',
  'router:redirect',
  'hydrate',
  'ready',
  'error',
] as const

export type StartupStage = (typeof STARTUP_STAGES)[number]

export const STARTUP_STAGE_DETAILS = [
  'incompatible',
  'onboarding',
  'picker',
  'ready',
] as const

export type StartupStageDetail = (typeof STARTUP_STAGE_DETAILS)[number]

export const STARTUP_ERROR_CODES = [
  'timeout',
  'profile_bootstrap_failed',
  'navigation_failed',
  'hydration_failed',
  'startup_failed',
] as const

export type StartupErrorCode = (typeof STARTUP_ERROR_CODES)[number]

export const STARTUP_WARNING_CODES = [
  'router_ready_timeout',
  'router_ready_failed',
  'settings_hydration_failed',
  'diagnostics_init_failed',
  'notifications_start_failed',
  'automation_events_init_failed',
] as const

export type StartupWarningCode = (typeof STARTUP_WARNING_CODES)[number]

export const STARTUP_OPERATIONS = [
  'profiles_initialize',
  'router_ready',
  'router_redirect',
] as const

export type StartupOperation = (typeof STARTUP_OPERATIONS)[number]

const STARTUP_STAGE_SET: ReadonlySet<string> = new Set(STARTUP_STAGES)
const STARTUP_STAGE_DETAIL_SET: ReadonlySet<string> = new Set(STARTUP_STAGE_DETAILS)
const STARTUP_ERROR_CODE_SET: ReadonlySet<string> = new Set(STARTUP_ERROR_CODES)
const STARTUP_WARNING_CODE_SET: ReadonlySet<string> = new Set(STARTUP_WARNING_CODES)
const STARTUP_OPERATION_SET: ReadonlySet<string> = new Set(STARTUP_OPERATIONS)

export function toSafeStartupStage(value: unknown): StartupStage {
  return typeof value === 'string' && STARTUP_STAGE_SET.has(value)
    ? (value as StartupStage)
    : 'boot'
}

function toSafeStartupStageDetail(value: unknown): StartupStageDetail | null {
  return typeof value === 'string' && STARTUP_STAGE_DETAIL_SET.has(value)
    ? (value as StartupStageDetail)
    : null
}

export function toSafeStartupErrorCode(value: unknown): StartupErrorCode | null {
  return typeof value === 'string' && STARTUP_ERROR_CODE_SET.has(value)
    ? (value as StartupErrorCode)
    : null
}

function toSafeStartupWarningCode(value: unknown): StartupWarningCode | null {
  return typeof value === 'string' && STARTUP_WARNING_CODE_SET.has(value)
    ? (value as StartupWarningCode)
    : null
}

function toSafeStartupOperation(value: unknown): StartupOperation | undefined {
  return typeof value === 'string' && STARTUP_OPERATION_SET.has(value)
    ? (value as StartupOperation)
    : undefined
}

export class StartupDiagnosticError extends Error {
  readonly code: StartupErrorCode
  readonly operation?: StartupOperation

  constructor(code: StartupErrorCode, operation?: StartupOperation) {
    const safeCode = toSafeStartupErrorCode(code) ?? 'startup_failed'
    const safeOperation = toSafeStartupOperation(operation)
    super(safeOperation ? `${safeCode}:${safeOperation}` : safeCode)
    this.name = 'StartupDiagnosticError'
    this.code = safeCode
    this.operation = safeOperation
  }
}

const stage = ref<StartupStage>('boot')
const errorCode = ref<StartupErrorCode | null>(null)
const failedStage = ref<StartupStage | null>(null)

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

function sendFrontendLog(message: string, alwaysOnTauri = false): void {
  if (!isTauriRuntime()) return
  if (!alwaysOnTauri && !isMobilePlatform) return
  try {
    void useLocalApi().invoke('frontend_log', { message }).catch(() => {})
  } catch {
    // Non-Tauri environments ignore backend log forwarding.
  }
}

export function classifyStartupError(atStage: StartupStage, err: unknown): StartupErrorCode {
  if (err instanceof StartupDiagnosticError) {
    return toSafeStartupErrorCode(err.code) ?? 'startup_failed'
  }
  const safeStage = toSafeStartupStage(atStage)
  switch (safeStage) {
    case 'profiles:incompatible':
    case 'profiles:list':
    case 'profiles:cleanup':
    case 'profiles:active':
    case 'profiles:session':
    case 'profiles:identity':
      return 'profile_bootstrap_failed'
    case 'router:ready':
    case 'router:redirect':
      return 'navigation_failed'
    case 'hydrate':
      return 'hydration_failed'
    case 'boot':
    case 'ready':
    case 'error':
      return 'startup_failed'
    default: {
      const _exhaustive: never = safeStage
      return _exhaustive
    }
  }
}

export function reportStartupStage(next: StartupStage, detail?: StartupStageDetail): void {
  const safeStage = toSafeStartupStage(next)
  const safeDetail = toSafeStartupStageDetail(detail)
  stage.value = safeStage
  if (safeStage !== 'error') {
    errorCode.value = null
    failedStage.value = null
  }
  const suffix = safeDetail ? ` detail=${safeDetail}` : ''
  sendFrontendLog(`[startup] stage=${safeStage}${suffix}`, false)
}

export function reportStartupWarning(atStage: StartupStage, code: StartupWarningCode): void {
  const safeStage = toSafeStartupStage(atStage)
  const safeCode = toSafeStartupWarningCode(code) ?? 'router_ready_failed'
  const line = `[startup] warning stage=${safeStage} code=${safeCode}`
  console.warn(line)
  sendFrontendLog(line, false)
}

export function reportStartupError(atStage: StartupStage, err: unknown): StartupErrorCode {
  const safeStage = toSafeStartupStage(atStage)
  const code = classifyStartupError(safeStage, err)
  failedStage.value = safeStage
  stage.value = 'error'
  errorCode.value = code
  const line = `[startup] error stage=${safeStage} code=${code}`
  console.error(line)
  sendFrontendLog(line, true)
  return code
}

export function resetStartupDiagnostics(): void {
  stage.value = 'boot'
  errorCode.value = null
  failedStage.value = null
}

/**
 * Race a startup promise against a bounded timeout so no IPC or router call
 * can leave the app permanently stuck on `AppStartupStatus`.
 */
export function withStartupTimeout<T>(
  promise: Promise<T>,
  timeoutMs: number,
  operation: StartupOperation,
): Promise<T> {
  const safeOperation = toSafeStartupOperation(operation)
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new StartupDiagnosticError('timeout', safeOperation))
    }, timeoutMs)
    promise.then(
      (value) => {
        clearTimeout(timer)
        resolve(value)
      },
      (err) => {
        clearTimeout(timer)
        reject(err)
      },
    )
  })
}

/**
 * Wait for `router.isReady()` safely without deadlocking.
 *
 * In `vue-router` v4, if the initial navigation triggered by `app.use(router)`
 * fails *before* `router.isReady()` is awaited, `markAsReady(err)` leaves
 * `ready = false` with an empty handler list, and any subsequent call to
 * `router.isReady()` returns a Promise that never settles. Bounding the wait
 * and observing `router.onError` prevents that infinite hang while still
 * letting normal initial navigations finish before boot redirects run.
 */
export async function waitForRouterReady(
  router: Router,
  timeoutMs: number,
  getPriorError?: () => unknown,
): Promise<void> {
  const prior = getPriorError?.()
  if (prior) throw new StartupDiagnosticError('navigation_failed', 'router_ready')

  const cleanups: Array<() => void> = []

  try {
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new StartupDiagnosticError('timeout', 'router_ready'))
      }, timeoutMs)
      cleanups.push(() => clearTimeout(timer))

      const removeErrorListener = router.onError(() => {
        reject(new StartupDiagnosticError('navigation_failed', 'router_ready'))
      })
      cleanups.push(removeErrorListener)

      router.isReady().then(
        () => resolve(),
        () => reject(new StartupDiagnosticError('navigation_failed', 'router_ready')),
      )
    })
  } finally {
    for (const fn of cleanups) fn()
  }
}

export function useStartupDiagnostics() {
  return {
    stage: readonly(stage),
    errorCode: readonly(errorCode),
    failedStage: readonly(failedStage),
  }
}
