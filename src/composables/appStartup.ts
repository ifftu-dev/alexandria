import { readonly, ref } from 'vue'
import type { Router } from 'vue-router'
import { isMobilePlatform } from './usePlatform'
import { useLocalApi } from './useLocalApi'
import { errorMessage } from '@/utils/errorMessage'

export type StartupStage =
  | 'boot'
  | 'profiles:incompatible'
  | 'profiles:list'
  | 'profiles:cleanup'
  | 'profiles:active'
  | 'profiles:session'
  | 'profiles:identity'
  | 'router:ready'
  | 'router:redirect'
  | 'hydrate'
  | 'ready'
  | 'error'

const stage = ref<StartupStage>('boot')
const error = ref<string | null>(null)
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

export function reportStartupStage(next: StartupStage, detail?: string): void {
  stage.value = next
  if (next !== 'error') {
    error.value = null
    failedStage.value = null
  }
  const suffix = detail ? ` (${detail})` : ''
  sendFrontendLog(`[startup] stage=${next}${suffix}`, false)
}

export function reportStartupError(atStage: StartupStage, err: unknown): string {
  const msg = errorMessage(err)
  failedStage.value = atStage
  stage.value = 'error'
  error.value = msg
  console.error(`[startup] failed at ${atStage}: ${msg}`, err)
  sendFrontendLog(`[startup] ERROR stage=${atStage}: ${msg}`, true)
  return msg
}

export function resetStartupDiagnostics(): void {
  stage.value = 'boot'
  error.value = null
  failedStage.value = null
}

/**
 * Race a startup promise against a bounded timeout so no IPC or router call
 * can leave the app permanently stuck on `AppStartupStatus`.
 */
export function withStartupTimeout<T>(
  promise: Promise<T>,
  timeoutMs: number,
  label: string,
): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error(`${label} timed out after ${timeoutMs}ms`))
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
  if (prior) throw prior

  const cleanups: Array<() => void> = []

  try {
    await new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => {
        reject(new Error(`router.isReady timed out after ${timeoutMs}ms`))
      }, timeoutMs)
      cleanups.push(() => clearTimeout(timer))

      const removeErrorListener = router.onError((err) => {
        reject(err)
      })
      cleanups.push(removeErrorListener)

      router.isReady().then(
        () => resolve(),
        (err) => reject(err),
      )
    })
  } finally {
    for (const fn of cleanups) fn()
  }
}

export function useStartupDiagnostics() {
  return {
    stage: readonly(stage),
    error: readonly(error),
    failedStage: readonly(failedStage),
  }
}
