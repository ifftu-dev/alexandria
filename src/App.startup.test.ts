import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest'
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import type { Router } from 'vue-router'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  listen: vi.fn(async () => () => {}),
}))

vi.mock('@tauri-apps/api/core', () => ({
  invoke: mocks.invoke,
  isTauri: () => true,
}))

vi.mock('@tauri-apps/api/event', () => ({
  listen: mocks.listen,
}))

vi.mock('@tauri-apps/plugin-os', () => ({
  platform: () => 'android',
  locale: async () => 'en-US',
}))

function stubMatchMedia() {
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: vi.fn(() => ({
      matches: false,
      media: '',
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  })
}

// Startup awaits IPC, router readiness and lazy route chunks whose load time
// depends on machine load, so tests wait on observable state, bounded below
// the default 5 s test timeout, instead of a fixed number of ticks.
const WAIT = { timeout: 4_000, interval: 10 }

async function waitUntil(condition: () => void) {
  await vi.waitFor(async () => {
    await flushPromises()
    condition()
  }, WAIT)
}

const mounted: VueWrapper[] = []

async function mountApp() {
  const { default: App } = await import('./App.vue')
  const { default: router } = await import('./router')
  const { i18n } = await import('./i18n')
  const wrapper = mount(App, { global: { plugins: [router, i18n] } })
  mounted.push(wrapper)
  return { wrapper, router }
}

function startupDone(wrapper: VueWrapper, router: Router, routeName: string) {
  return () => {
    expect(wrapper.find('[role="status"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).toBe(routeName)
  }
}

describe('App.vue mobile startup & recovery', () => {
  beforeEach(() => {
    vi.resetModules()
    mocks.invoke.mockReset()
    mocks.listen.mockClear()
    window.history.replaceState({}, '', '/')
    stubMatchMedia()
  })

  afterEach(() => {
    while (mounted.length) mounted.pop()?.unmount()
    vi.useRealTimers()
  })

  it('exits AppStartupStatus and routes to /onboarding on cold launch with no profiles', async () => {
    mocks.invoke.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case 'get_incompatible_profile_data':
          return null
        case 'list_profiles':
          return []
        case 'get_profile_cleanup_required':
          return false
        case 'get_active_profile_id':
          return null
        default:
          return null
      }
    })

    const { wrapper, router } = await mountApp()
    await waitUntil(startupDone(wrapper, router, 'onboarding'))

    expect(wrapper.find('[role="status"]').exists()).toBe(false)
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).toBe('onboarding')
  })

  it('routes to /profiles (locked gate) when profiles exist and none is unlocked', async () => {
    mocks.invoke.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case 'get_incompatible_profile_data':
          return null
        case 'list_profiles':
          return [{
            id: 'p-1',
            username: 'ada',
            display_name: 'Ada',
            avatar: { kind: 'emoji', value: '🦉' },
            unlock_mode: 'password',
            roles: ['learner'],
          }]
        case 'get_profile_cleanup_required':
          return false
        case 'get_active_profile_id':
          return null
        default:
          return null
      }
    })

    const { wrapper, router } = await mountApp()
    await waitUntil(startupDone(wrapper, router, 'profiles'))

    expect(wrapper.find('[role="status"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).toBe('profiles')
  })

  it('keeps profile gate intact, surfaces retryable localized stage diagnostics, and redacts raw errors from UI, console, and IPC logs', async () => {
    const privatePath = '/Users/alice/private-vault-9421/profiles.db'
    const privateProfileId = 'profile-secret-id-7731'
    const privateQuery = '?invite_token=tok_secret_9911'
    const privateStackMarker = 'secretStackFrame_8822'
    const sensitiveMarkers = [privatePath, privateProfileId, privateQuery, privateStackMarker, 'raw-backend-detail']

    const tauriWindow = window as unknown as Record<string, unknown>
    const hadTauriInternals = '__TAURI_INTERNALS__' in tauriWindow
    const prevTauriInternals = tauriWindow.__TAURI_INTERNALS__
    tauriWindow.__TAURI_INTERNALS__ = {}

    const consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    const consoleWarnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const frontendLogs: string[] = []

    let fail = true
    mocks.invoke.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'frontend_log') {
        frontendLogs.push(String(args?.message ?? ''))
        return null
      }
      if (cmd === 'list_profiles' && fail) {
        const err = new Error(`raw-backend-detail ${privatePath} ${privateProfileId} ${privateQuery}`)
        err.stack = `Error: ${err.message}\n    at ${privateStackMarker} (${privatePath}:42:7)`
        throw err
      }
      switch (cmd) {
        case 'get_incompatible_profile_data':
          return null
        case 'list_profiles':
          return []
        case 'get_profile_cleanup_required':
          return false
        case 'get_active_profile_id':
          return null
        default:
          return null
      }
    })

    try {
      const { wrapper, router } = await mountApp()
      await waitUntil(() => expect(wrapper.find('[role="alert"]').exists()).toBe(true))

      // Startup error stays on the locked startup screen (never bypasses gates).
      expect(wrapper.find('[role="alert"]').exists()).toBe(true)
      expect(wrapper.get('[data-testid="startup-stage"]').text()).toBe('profiles:list')
      expect(wrapper.get('[data-testid="startup-error"]').attributes('data-error-code')).toBe('profile_bootstrap_failed')
      expect(wrapper.get('[data-testid="startup-error"]').text()).toBe(
        'Alexandria could not open your local profiles. Retry, or restart Alexandria.',
      )

      // Structured allowlisted diagnostics are emitted; zero raw/private markers leak.
      expect(consoleErrorSpy).toHaveBeenCalledWith('[startup] error stage=profiles:list code=profile_bootstrap_failed')
      expect(frontendLogs).toContain('[startup] error stage=profiles:list code=profile_bootstrap_failed')

      const combinedSurfaces = [
        wrapper.html(),
        JSON.stringify(consoleErrorSpy.mock.calls),
        JSON.stringify(consoleWarnSpy.mock.calls),
        JSON.stringify(frontendLogs),
      ].join('\n')
      for (const marker of sensitiveMarkers) {
        expect(combinedSurfaces).not.toContain(marker)
      }

      // Retrying once backend recovers completes boot cleanly.
      fail = false
      await wrapper.get('[data-testid="startup-retry"]').trigger('click')
      await waitUntil(startupDone(wrapper, router, 'onboarding'))

      expect(wrapper.find('[role="alert"]').exists()).toBe(false)
      expect(router.currentRoute.value.name).toBe('onboarding')
    } finally {
      consoleErrorSpy.mockRestore()
      consoleWarnSpy.mockRestore()
      if (hadTauriInternals) tauriWindow.__TAURI_INTERNALS__ = prevTauriInternals
      else delete tauriWindow.__TAURI_INTERNALS__
    }
  })

  it('redacts paths, params, query strings, and raw error objects in router.onError diagnostics', async () => {
    const privateLinkId = 'child-link-secret-4411'
    const privateQuery = 'invite=secret_query_5522'
    const privateErrorText = 'chunk-load-secret-6633'
    const privateStackMarker = 'routerSecretFrame_7744'
    const sensitiveMarkers = [privateLinkId, privateQuery, privateErrorText, privateStackMarker]

    const consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { default: router, getInitialNavigationError, clearInitialNavigationError } = await import('./router')
    clearInitialNavigationError()

    const removeGuard = router.beforeEach((to) => {
      if (to.name === 'guardian-child-detail') {
        const err = new Error(`${privateErrorText} /guardian/child/${privateLinkId}?${privateQuery}`)
        err.stack = `Error: ${err.message}\n    at ${privateStackMarker} (/secret/router.ts:10:2)`
        throw err
      }
      return true
    })

    try {
      await router.push(`/guardian/child/${privateLinkId}?${privateQuery}`).catch(() => {})

      expect(consoleErrorSpy).toHaveBeenCalledWith(
        '[router] navigation_error route=guardian-child-detail code=navigation_failed',
      )
      expect(getInitialNavigationError()).toBe('navigation_failed')

      const logged = JSON.stringify(consoleErrorSpy.mock.calls)
      for (const marker of sensitiveMarkers) {
        expect(logged).not.toContain(marker)
      }
    } finally {
      removeGuard()
      clearInitialNavigationError()
      consoleErrorSpy.mockRestore()
    }
  })

  it('holds the startup status while profile IPC is pending, then routes once it resolves', async () => {
    let listRequested = false
    let resolveProfiles: (profiles: unknown[]) => void = () => {}
    const profiles = new Promise<unknown[]>((resolve) => { resolveProfiles = resolve })
    mocks.invoke.mockImplementation(async (cmd: string) => {
      switch (cmd) {
        case 'list_profiles':
          listRequested = true
          return profiles
        case 'get_profile_cleanup_required':
          return false
        default:
          return null
      }
    })

    const { wrapper, router } = await mountApp()
    await waitUntil(() => expect(listRequested).toBe(true))

    // Still booting: the gate holds the status screen and does not route.
    expect(wrapper.find('[role="status"]').exists()).toBe(true)
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).not.toBe('onboarding')

    resolveProfiles([])
    await waitUntil(startupDone(wrapper, router, 'onboarding'))

    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
  })

  it('waitForRouterReady does not deadlock or leak raw errors if router.isReady never settles or initial navigation errored', async () => {
    const { waitForRouterReady, StartupDiagnosticError } = await import('./composables/appStartup')
    const privateMarker = 'chunk_secret_path_9988'

    // Case 1: prior initial navigation error already captured before isReady() is awaited.
    const neverSettlingRouter = {
      isReady: () => new Promise<void>(() => {}),
      onError: () => () => {},
    } as unknown as Router

    await expect(
      waitForRouterReady(neverSettlingRouter, 500, () => new Error(privateMarker)),
    ).rejects.toSatisfy((err: unknown) => (
      err instanceof StartupDiagnosticError
      && err.code === 'navigation_failed'
      && !err.message.includes(privateMarker)
    ))

    // Case 2: router.isReady() never settles and no error listener fires -> bounded timeout.
    await expect(waitForRouterReady(neverSettlingRouter, 30)).rejects.toSatisfy((err: unknown) => (
      err instanceof StartupDiagnosticError && err.code === 'timeout'
    ))
  })
})
