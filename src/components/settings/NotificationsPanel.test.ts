import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import fr from '@/locales/fr'
import type { NotificationPermissionOutcome, PushStatus } from '@/types'
import NotificationsPanel from './NotificationsPanel.vue'

const mocks = vi.hoisted(() => ({
  status: null as PushStatus | null,
  register: vi.fn(),
  requestPermission: vi.fn(),
  settings: {} as Record<string, import('vue').Ref<unknown>>,
  setters: {} as Record<string, ReturnType<typeof vi.fn>>,
}))
vi.mock('@/composables/usePlatform', () => ({ isMobilePlatform: true }))
vi.mock('@/composables/profileSession', () => ({ getProfileSessionToken: () => 'session' }))
vi.mock('@/composables/useSettings', () => ({
  useSetting: (key: string) => {
    let cell = mocks.settings[key]
    if (!cell) {
      const initial =
        key === 'notifications.quiet_hours_enabled'
          ? false
          : key === 'notifications.availability'
            ? 'available'
            : key === 'notifications.quiet_hours_start'
              ? '22:00'
              : key === 'notifications.quiet_hours_end'
                ? '07:00'
                : true
      cell = ref(initial)
      mocks.settings[key] = cell
    }
    const setter =
      mocks.setters[key] ??
      (mocks.setters[key] = vi.fn(async (v: unknown) => {
        cell.value = v
      }))
    return { ref: cell, set: setter }
  },
}))
vi.mock('@/composables/useNotifications', () => ({
  useNotifications: () => ({
    pushStatus: ref(mocks.status),
    refreshPushStatus: vi.fn(async () => mocks.status),
    registerPush: mocks.register,
    setPushEnabled: vi.fn(),
    requestPermission: mocks.requestPermission,
  }),
}))

function status(overrides: Partial<PushStatus>): PushStatus {
  return { enabled: true, pending_cleanup: false, pending_registration: false, paused_by_organisations: false,
    supported: true, registered: false, platform: 'fcm', cloud_origin: 'https://cloud.example', last_error_code: null, last_error_detail: null, ...overrides }
}

const RouterLink = { props: ['to'], template: '<a :href="to" data-testid="router-link"><slot /></a>' }
const render = (locale: 'en' | 'fr' = 'en') => mount(NotificationsPanel, {
  global: { plugins: [createI18n({ legacy: false, locale, messages: { en, fr } })], stubs: { RouterLink } },
})

beforeEach(() => {
  mocks.register.mockReset()
  mocks.requestPermission.mockReset()
  for (const key of Object.keys(mocks.settings)) delete mocks.settings[key]
  for (const key of Object.keys(mocks.setters)) delete mocks.setters[key]
})

describe('NotificationsPanel push status', () => {
  it('explains that push is paused by the organisations switch and links to it', async () => {
    mocks.status = status({ paused_by_organisations: true })
    const wrapper = render()
    await flushPromises()
    const paused = wrapper.find('[data-testid=push-paused-by-organisations]')
    expect(paused.exists()).toBe(true)
    expect(paused.text()).toContain(en.notifications.settings.pushPausedByOrganisations)
    expect(paused.find('a').attributes('href')).toBe('/settings/organisations')
    expect(paused.find('a').text()).toBe(en.notifications.settings.pushPausedOpenOrganisations)
    expect(wrapper.findAll('button').some((b) => b.text() === en.notifications.settings.register)).toBe(false)
  })

  it('says nothing about organisations while they are on', async () => {
    mocks.status = status({})
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid=push-paused-by-organisations]').exists()).toBe(false)
    expect(wrapper.findAll('button').some((b) => b.text() === en.notifications.settings.register)).toBe(true)
  })
})

describe('NotificationsPanel push errors', () => {
  const codes = Object.keys(en.notifications.settings.pushErrors) as Array<keyof typeof en.notifications.settings.pushErrors>

  it.each(codes)('shows the translated message for %s and never the raw detail', async (code) => {
    mocks.status = status({ last_error_code: code, last_error_detail: 'Cloud push request returned 503' })
    const wrapper = render()
    await flushPromises()
    const error = wrapper.find('[data-testid=push-error]')
    expect(error.text()).toBe(en.notifications.settings.pushErrors[code])
    expect(wrapper.text()).not.toContain('Cloud push request returned 503')
  })

  it('shows the message in the profile language', async () => {
    mocks.status = status({ last_error_code: 'cloud_unreachable', last_error_detail: 'Cloud push request failed' })
    const wrapper = render('fr')
    await flushPromises()
    expect(wrapper.find('[data-testid=push-error]').text()).toBe(fr.notifications.settings.pushErrors.cloud_unreachable)
    expect(fr.notifications.settings.pushErrors.cloud_unreachable).not.toBe(en.notifications.settings.pushErrors.cloud_unreachable)
  })

  it('shows no error line when the last attempt succeeded', async () => {
    mocks.status = status({})
    const wrapper = render()
    await flushPromises()
    expect(wrapper.find('[data-testid=push-error]').exists()).toBe(false)
  })
})

describe('NotificationsPanel permission request', () => {
  const outcomes: Record<NotificationPermissionOutcome, string> = {
    granted: en.notifications.settings.permissionGranted,
    denied: en.notifications.settings.permissionDenied,
    prompt_unavailable: en.notifications.settings.permissionPromptUnavailable,
  }

  it.each(Object.entries(outcomes))('surfaces translated feedback for %s', async (outcome, expected) => {
    mocks.status = status({})
    mocks.requestPermission.mockResolvedValue(outcome)
    const wrapper = render()
    await flushPromises()
    await wrapper.findAll('button').find((b) => b.text() === en.notifications.settings.permission)!.trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid=permission-outcome]').text()).toBe(expected)
  })
})

describe('NotificationsPanel availability, quiet hours, and communication', () => {
  it('switches availability between available, focus, and dnd', async () => {
    mocks.status = status({})
    const wrapper = render()
    await flushPromises()

    expect(wrapper.find('[data-testid=availability-available]').attributes('aria-checked')).toBe('true')
    await wrapper.find('[data-testid=availability-focus]').trigger('click')
    await flushPromises()
    expect(mocks.setters['notifications.availability']).toHaveBeenCalledWith('focus')
    expect(wrapper.find('[data-testid=availability-focus]').attributes('aria-checked')).toBe('true')

    await wrapper.find('[data-testid=availability-dnd]').trigger('click')
    await flushPromises()
    expect(mocks.setters['notifications.availability']).toHaveBeenCalledWith('dnd')
  })

  it('enables quiet hours, updates start/end times, and toggles urgent safety override', async () => {
    mocks.status = status({})
    const wrapper = render()
    await flushPromises()

    expect(wrapper.find('[data-testid=quiet-hours-window]').exists()).toBe(false)
    await wrapper.find('[data-testid=switch-quiet-hours]').trigger('click')
    await flushPromises()

    expect(mocks.setters['notifications.quiet_hours_enabled']).toHaveBeenCalledWith(true)
    expect(wrapper.find('[data-testid=quiet-hours-window]').exists()).toBe(true)
    expect(wrapper.find('[data-testid=quiet-hours-overnight]').exists()).toBe(true)

    const startInput = wrapper.find('[data-testid=quiet-hours-start]')
    await startInput.setValue('21:30')
    await startInput.trigger('change')
    await flushPromises()
    expect(mocks.setters['notifications.quiet_hours_start']).toHaveBeenCalledWith('21:30')

    await wrapper.find('[data-testid=switch-urgent-override]').trigger('click')
    await flushPromises()
    expect(mocks.setters['notifications.allow_urgent_override']).toHaveBeenCalledWith(false)
  })

  it('toggles classroom, credentials, and interviews communication categories', async () => {
    mocks.status = status({})
    const wrapper = render()
    await flushPromises()

    await wrapper.find('[data-testid=switch-comm-classroom]').trigger('click')
    await wrapper.find('[data-testid=switch-comm-credentials]').trigger('click')
    await wrapper.find('[data-testid=switch-comm-interviews]').trigger('click')
    await flushPromises()

    expect(mocks.setters['notifications.comm_classroom']).toHaveBeenCalledWith(false)
    expect(mocks.setters['notifications.comm_credentials']).toHaveBeenCalledWith(false)
    expect(mocks.setters['notifications.comm_interviews']).toHaveBeenCalledWith(false)
  })
})
