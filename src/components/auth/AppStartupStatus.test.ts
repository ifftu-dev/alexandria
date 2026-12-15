import { mount } from '@vue/test-utils'
import { afterEach, expect, test, vi } from 'vitest'
import { i18n } from '@/i18n'
import AppStartupStatus from './AppStartupStatus.vue'

afterEach(() => { vi.useRealTimers() })

test('a slow start adds "taking longer" under the current step after about two seconds', async () => {
  vi.useFakeTimers()
  const startup = mount(AppStartupStatus, { global: { plugins: [i18n] } })
  const status = startup.get('[role="status"]')
  expect(status.text()).toBe('Initializing…')
  await vi.advanceTimersByTimeAsync(1500)
  expect(status.text()).not.toContain('Taking longer than expected')
  await vi.advanceTimersByTimeAsync(600)
  expect(status.text()).toContain('Initializing…')
  expect(status.text()).toContain('Taking longer than expected')
  startup.unmount()
  expect(vi.getTimerCount()).toBe(0)
})

test('renders localized guidance and safe stage for allowlisted error codes and emits retry', async () => {
  const startup = mount(AppStartupStatus, {
    props: {
      stage: 'profiles:list',
      errorCode: 'timeout',
    },
    global: { plugins: [i18n] },
  })

  expect(startup.find('[role="alert"]').exists()).toBe(true)
  expect(startup.get('[data-testid="startup-stage"]').text()).toBe('profiles:list')
  expect(startup.get('[data-testid="startup-error"]').attributes('data-error-code')).toBe('timeout')
  expect(startup.get('[data-testid="startup-error"]').text()).toBe(
    'Starting took too long. Retry, or restart Alexandria if this keeps happening.',
  )

  await startup.get('[data-testid="startup-retry"]').trigger('click')
  expect(startup.emitted('retry')).toHaveLength(1)
  startup.unmount()
})

test('sanitizes untrusted stage and errorCode inputs instead of rendering raw private text', () => {
  const secretStage = '/Users/alice/secret-profile-8812'
  const secretError = 'raw-error?token=secret_9912'
  const startup = mount(AppStartupStatus, {
    props: {
      stage: secretStage as never,
      errorCode: secretError as never,
    },
    global: { plugins: [i18n] },
  })

  expect(startup.get('[data-testid="startup-stage"]').text()).toBe('boot')
  expect(startup.get('[data-testid="startup-error"]').attributes('data-error-code')).toBe('startup_failed')
  expect(startup.html()).not.toContain(secretStage)
  expect(startup.html()).not.toContain(secretError)
  startup.unmount()
})
