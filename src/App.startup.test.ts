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

  it('keeps profile gate intact and surfaces retryable stage diagnostics when profile IPC fails', async () => {
    let fail = true
    mocks.invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'list_profiles' && fail) {
        throw new Error('profile store unavailable')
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

    const { wrapper, router } = await mountApp()
    await waitUntil(() => expect(wrapper.find('[role="alert"]').exists()).toBe(true))

    // Startup error stays on the locked startup screen (never bypasses gates).
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="startup-stage"]').text()).toBe('profiles:list')
    expect(wrapper.get('[data-testid="startup-error"]').text()).toContain('profile store unavailable')

    // Retrying once backend recovers completes boot cleanly.
    fail = false
    await wrapper.get('[data-testid="startup-retry"]').trigger('click')
    await waitUntil(startupDone(wrapper, router, 'onboarding'))

    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).toBe('onboarding')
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

  it('waitForRouterReady does not deadlock if router.isReady never settles or initial navigation errored', async () => {
    const { waitForRouterReady } = await import('./composables/appStartup')

    // Case 1: prior initial navigation error already captured before isReady() is awaited.
    const neverSettlingRouter = {
      isReady: () => new Promise<void>(() => {}),
      onError: () => () => {},
    } as unknown as Router

    await expect(
      waitForRouterReady(neverSettlingRouter, 500, () => new Error('chunk load failed')),
    ).rejects.toThrow('chunk load failed')

    // Case 2: router.isReady() never settles and no error listener fires -> bounded timeout.
    await expect(waitForRouterReady(neverSettlingRouter, 30)).rejects.toThrow('router.isReady timed out')
  })
})
