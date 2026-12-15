import { describe, expect, it, vi, beforeEach, afterEach } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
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

async function settle(ticks = 6) {
  for (let i = 0; i < ticks; i++) {
    await flushPromises()
    await new Promise((r) => setTimeout(r, 15))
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

    const { default: App } = await import('./App.vue')
    const { default: router } = await import('./router')
    const { i18n } = await import('./i18n')

    const wrapper = mount(App, { global: { plugins: [router, i18n] } })
    await settle()

    expect(wrapper.find('[role="status"]').exists()).toBe(false)
    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).toBe('onboarding')
    wrapper.unmount()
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

    const { default: App } = await import('./App.vue')
    const { default: router } = await import('./router')
    const { i18n } = await import('./i18n')

    const wrapper = mount(App, { global: { plugins: [router, i18n] } })
    await settle()

    expect(wrapper.find('[role="status"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).toBe('profiles')
    wrapper.unmount()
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

    const { default: App } = await import('./App.vue')
    const { default: router } = await import('./router')
    const { i18n } = await import('./i18n')

    const wrapper = mount(App, { global: { plugins: [router, i18n] } })
    await settle()

    // Startup error stays on the locked startup screen (never bypasses gates).
    expect(wrapper.find('[role="alert"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="startup-stage"]').text()).toBe('profiles:list')
    expect(wrapper.get('[data-testid="startup-error"]').text()).toContain('profile store unavailable')

    // Retrying once backend recovers completes boot cleanly.
    fail = false
    await wrapper.get('[data-testid="startup-retry"]').trigger('click')
    await settle()

    expect(wrapper.find('[role="alert"]').exists()).toBe(false)
    expect(router.currentRoute.value.name).toBe('onboarding')
    wrapper.unmount()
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
