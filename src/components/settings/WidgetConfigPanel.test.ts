import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import { SettingKeyUnregisteredError } from '@/domain/pluginAutomationSettingsKeys'
import { parseWidgetConfigMap } from '@/domain/widgetConfig'
import type { AccountRole } from '@/types'

const mocks = vi.hoisted(() => ({
  roles: null as ReturnType<typeof ref<AccountRole[]>> | null,
  byKey: null as ReturnType<typeof ref<Map<string, unknown>>> | null,
  settings: new Map<string, ReturnType<typeof ref<unknown>>>(),
  settingSet: vi.fn(),
}))

vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => {
    if (!mocks.roles) mocks.roles = ref<AccountRole[]>(['learner'])
    return { roles: mocks.roles }
  },
}))

vi.mock('@/composables/useSettings', () => ({
  useSettings: () => {
    if (!mocks.byKey) mocks.byKey = ref(new Map<string, unknown>())
    return { byKey: computed(() => mocks.byKey!.value) }
  },
  useSetting: (key: string) => {
    const setting = mocks.settings.get(key) ?? ref<unknown>(null)
    mocks.settings.set(key, setting)
    return {
      ref: setting,
      set: async (value: unknown) => {
        mocks.settingSet(value)
        setting.value = value
      },
    }
  },
}))

import { useDashboardWidgetPreferences, useWidgetConfig } from '@/composables/useWidgetConfig'
import WidgetConfigPanel from './WidgetConfigPanel.vue'

function render() {
  return mount(WidgetConfigPanel, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en } })],
    },
  })
}

describe('widgetConfig domain, consumer API, and WidgetConfigPanel', () => {
  beforeEach(() => {
    if (!mocks.roles) mocks.roles = ref<AccountRole[]>(['learner'])
    mocks.roles.value = ['learner']
    if (!mocks.byKey) mocks.byKey = ref(new Map<string, unknown>())
    mocks.byKey.value = new Map([['dashboard.widget_config_desktop', { is_default: false }]])
    mocks.settingSet.mockClear()
    mocks.settings.clear()
  })

  it('sanitizes out-of-range numbers and invalid select values on parse', () => {
    const parsed = parseWidgetConfigMap({
      continue_learning: { enabled: false, order: 2, options: { maxItems: 5, showProgressBar: 'bad' } },
      review_inbox: { enabled: true, order: 3, options: { maxItems: 99 } },
      upcoming_deadlines: { enabled: true, order: 0, options: { horizonDays: '999', includeCompleted: true } },
    })
    expect(parsed.continue_learning.enabled).toBe(false)
    // Continue learning no longer takes a count; a stored one is dropped.
    expect(parsed.continue_learning.options).not.toHaveProperty('maxItems')
    expect(parsed.continue_learning.options.showProgressBar).toBe(true)
    expect(parsed.review_inbox.options.maxItems).toBe(15)
    expect(parsed.upcoming_deadlines.options.horizonDays).toBe('7')
    expect(parsed.upcoming_deadlines.options.includeCompleted).toBe(true)
  })

  it('filters widgets by active profile roles', async () => {
    const learnerWrapper = render()
    await flushPromises()
    expect(learnerWrapper.find('[data-testid=widget-card-continue_learning]').exists()).toBe(true)
    expect(learnerWrapper.find('[data-testid=widget-card-review_inbox]').exists()).toBe(false)
    expect(learnerWrapper.find('[data-testid=widget-card-family_planner]').exists()).toBe(false)

    mocks.roles!.value = ['learner', 'instructor', 'parent']
    await flushPromises()
    expect(learnerWrapper.find('[data-testid=widget-card-review_inbox]').exists()).toBe(true)
    expect(learnerWrapper.find('[data-testid=widget-card-family_planner]').exists()).toBe(true)
  })

  it('supports draft editing, cancel discard, and save persistence via useSetting', async () => {
    const wrapper = render()
    await flushPromises()

    await wrapper.get('[data-testid=widget-toggle-continue_learning]').trigger('click')
    expect(wrapper.find('[data-testid=widget-unsaved-banner]').exists()).toBe(true)

    // Cancel discards unsaved changes.
    await wrapper.get('[data-testid=widget-cancel]').trigger('click')
    expect(wrapper.find('[data-testid=widget-unsaved-banner]').exists()).toBe(false)
    expect(mocks.settingSet).not.toHaveBeenCalled()

    // Edit again and save persists through useSetting.
    await wrapper.get('[data-testid=widget-toggle-continue_learning]').trigger('click')
    await wrapper.get('[data-testid=widget-save]').trigger('click')
    await flushPromises()

    expect(mocks.settingSet).toHaveBeenCalledTimes(1)
    const saved = mocks.settingSet.mock.calls[0]![0]
    expect(saved.continue_learning.enabled).toBe(false)
    expect(wrapper.get('[data-testid=widget-status]').text()).toContain('saved')
  })

  it('exposes dashboard consumption API and refuses silent writes when unregistered', async () => {
    const store = useWidgetConfig()
    const consumer = useDashboardWidgetPreferences()

    const next = parseWidgetConfigMap({
      continue_learning: { enabled: false, order: 0, options: {} },
      upcoming_deadlines: { enabled: true, order: 1, options: { horizonDays: '14' } },
    })
    await store.saveConfig(next)

    expect(consumer.isWidgetEnabled('continue_learning')).toBe(false)
    expect(consumer.isWidgetEnabled('upcoming_deadlines')).toBe(true)
    expect(consumer.getWidgetOption('upcoming_deadlines', 'horizonDays', '7')).toBe('14')
    expect(consumer.widgetOrder.value).not.toContain('continue_learning')
    expect(consumer.widgetOrder.value).toContain('upcoming_deadlines')

    mocks.byKey!.value = new Map()
    expect(consumer.persistenceAvailable.value).toBe(false)
    await expect(store.saveConfig(next)).rejects.toBeInstanceOf(SettingKeyUnregisteredError)
  })
})
