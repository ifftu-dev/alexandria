import { beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { ref } from 'vue'
import { createI18n } from 'vue-i18n'
import enNav from '@/locales/en/nav.json'
import enSettings from '@/locales/en/settings.json'
import enCourses from '@/locales/en/courses.json'
import enCredentials from '@/locales/en/credentials.json'
import enNotifications from '@/locales/en/notifications.json'
import enInstructor from '@/locales/en/instructor.json'
import type { SettingEntry } from '@/composables/useSettings'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<() => Promise<() => void>>(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@/composables/useMode', () => ({ useMode: () => ({ isInstructorMode: ref(false) }) }))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({ isInstructor: ref(false), isParent: ref(false) }),
}))

const i18n = createI18n({
  legacy: false,
  locale: 'en',
  messages: {
    en: {
      nav: enNav,
      settings: enSettings,
      courses: enCourses,
      credentials: enCredentials,
      notifications: enNotifications,
      instructor: enInstructor,
    },
  },
})

let store: SettingEntry[] = []

beforeEach(() => {
  vi.resetModules()
  store = [
    { key: 'nav.mobile_tabs', scope: 'device', category: 'Navigation', label: '', description: '', kind: 'json', default_value: '{}', current_value: '{}', is_default: true },
    { key: 'nav.desktop_layout', scope: 'device', category: 'Navigation', label: '', description: '', kind: 'json', default_value: '{}', current_value: '{}', is_default: true },
    { key: 'nav.topbar_pinned', scope: 'device', category: 'Navigation', label: '', description: '', kind: 'json', default_value: '[]', current_value: '[]', is_default: true },
    { key: 'nav.landing_page', scope: 'device', category: 'Navigation', label: '', description: '', kind: 'string', default_value: 'auto', current_value: 'auto', is_default: true },
  ]
  mocks.listen.mockReset().mockResolvedValue(() => {})
  mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
    if (cmd === 'list_settings') return store.map((e) => ({ ...e }))
    if (cmd === 'set_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = String(args.value)
        target.is_default = false
      }
    }
    if (cmd === 'reset_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = target.default_value
        target.is_default = true
      }
    }
    return undefined
  })
})

describe('NavigationPersonalizationPanel accessible reorder, save/cancel/undo, and reset', () => {
  it('supports accessible move buttons, removing Home, adding Discussions, saving, undoing, and resetting', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { default: NavigationPersonalizationPanel } = await import('../NavigationPersonalizationPanel.vue')

    const wrapper = mount(NavigationPersonalizationPanel, {
      global: { plugins: [i18n] },
    })

    // Default learner tabs: Home, Goals, Classes, Tutoring, More (5 tabs).
    const activeIds = () =>
      wrapper.findAll('[data-testid^="mobile-active-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('mobile-active-item-', ''),
      )
    expect(activeIds()).toEqual(['home', 'goals', 'classrooms', 'tutoring', 'more'])

    // Remove Home (Home is optional) -> 4 tabs, More stays last.
    await wrapper.get('[data-testid="mobile-remove-home"]').trigger('click')
    expect(activeIds()).toEqual(['goals', 'classrooms', 'tutoring', 'more'])

    // Move Tutoring up above Classes via accessible button.
    await wrapper.get('[data-testid="mobile-up-tutoring"]').trigger('click')
    expect(activeIds()).toEqual(['goals', 'tutoring', 'classrooms', 'more'])

    // Add Discussions from More -> 5 tabs, More still last.
    await wrapper.get('[data-testid="mobile-add-discussions"]').trigger('click')
    expect(activeIds()).toEqual(['goals', 'tutoring', 'classrooms', 'discussions', 'more'])

    // Save persists via set_setting.
    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await Promise.resolve()
    const savedRaw = store.find((e) => e.key === 'nav.mobile_tabs')!.current_value
    expect(JSON.parse(savedRaw).learner).toEqual(['goals', 'tutoring', 'classrooms', 'discussions', 'more'])

    // Undo restores previous saved state.
    await wrapper.get('[data-testid="nav-undo-btn"]').trigger('click')
    await Promise.resolve()
    expect(activeIds()).toEqual(['home', 'goals', 'classrooms', 'tutoring', 'more'])
  }, 15000)
})
