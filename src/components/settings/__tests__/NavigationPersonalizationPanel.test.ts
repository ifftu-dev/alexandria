import { beforeEach, describe, expect, it, vi } from 'vitest'
import { flushPromises, mount } from '@vue/test-utils'
import { computed, nextTick, ref } from 'vue'
import { createMemoryHistory, createRouter } from 'vue-router'
import { createI18n } from 'vue-i18n'
import enNav from '@/locales/en/nav.json'
import enSettings from '@/locales/en/settings.json'
import enCourses from '@/locales/en/courses.json'
import enCredentials from '@/locales/en/credentials.json'
import enNotifications from '@/locales/en/notifications.json'
import enInstructor from '@/locales/en/instructor.json'
import enWorkspaces from '@/locales/en/workspaces.json'
import enGuardian from '@/locales/en/guardian.json'
import type { SettingEntry } from '@/composables/useSettings'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<() => Promise<() => void>>(),
  profileLockedCallbacks: [] as (() => void)[],
  sessionToken: { value: 1 },
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@/composables/useProfiles', () => ({
  onProfileReady: () => () => {},
  onProfileLocked: (cb: () => void) => {
    mocks.profileLockedCallbacks.push(cb)
  },
}))
vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => mocks.sessionToken.value,
}))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    roles: ref([]),
    hasRole: () => true,
    isInstructor: computed(() => true),
    isParent: computed(() => false),
    staffCourses: ref([]),
    openingsAvailable: ref(true),
  }),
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
      guardian: enGuardian,
      workspaces: enWorkspaces,
    },
  },
})

let store: SettingEntry[] = []
let failNextSet = false
let setDelayMs = 0
const setCalls: string[] = []

function makeStore(): SettingEntry[] {
  return [
    { key: 'nav.mobile_tabs', scope: 'sync', category: 'Navigation', label: '', description: '', kind: 'json', default_value: '{}', current_value: '{}', is_default: true },
    { key: 'nav.desktop_layout', scope: 'sync', category: 'Navigation', label: '', description: '', kind: 'json', default_value: '{}', current_value: '{}', is_default: true },
    { key: 'nav.topbar_pinned', scope: 'sync', category: 'Navigation', label: '', description: '', kind: 'json', default_value: '{}', current_value: '{}', is_default: true },
    { key: 'nav.start_pages_desktop', scope: 'sync', category: 'Workspaces', label: '', description: '', kind: 'json', default_value: '{}', current_value: '{}', is_default: true },
    { key: 'workspace.added', scope: 'device', category: 'Workspaces', label: '', description: '', kind: 'json', default_value: '[]', current_value: '[]', is_default: true },
    { key: 'workspace.current', scope: 'device', category: 'Workspaces', label: '', description: '', kind: 'string', default_value: 'learn', current_value: 'learn', is_default: true },
    { key: 'workspace.offers_declined', scope: 'device', category: 'Workspaces', label: '', description: '', kind: 'json', default_value: '[]', current_value: '[]', is_default: true },
    { key: 'workspace.accents', scope: 'sync', category: 'Workspaces', label: '', description: '', kind: 'json', default_value: '{}', current_value: '{}', is_default: true },
    { key: 'ui.accent', scope: 'sync', category: 'Workspaces', label: '', description: '', kind: 'string', default_value: 'indigo', current_value: 'indigo', is_default: true },
    { key: 'guardian.start_screen', scope: 'sync', category: 'Guardian', label: '', description: '', kind: 'string', default_value: 'notebooks', current_value: 'notebooks', is_default: true },
    // A floating chat button leaves all five tab places to customise; the
    // raised Ask tab (the default) is covered on its own below.
    { key: 'ui.chat_entry', scope: 'sync', category: 'Appearance', label: '', description: '', kind: 'string', default_value: 'tab', current_value: 'floating', is_default: false },
  ]
}

beforeEach(() => {
  vi.resetModules()
  mocks.profileLockedCallbacks = []
  mocks.sessionToken.value = 1
  failNextSet = false
  setDelayMs = 0
  setCalls.length = 0
  store = makeStore()
  mocks.listen.mockReset().mockResolvedValue(() => {})
  mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
    if (cmd === 'list_settings') return store.map((e) => ({ ...e }))
    if (cmd === 'set_setting' && args) {
      if (setDelayMs > 0) await new Promise((r) => setTimeout(r, setDelayMs))
      if (failNextSet) {
        failNextSet = false
        throw new Error('disk busy')
      }
      setCalls.push(String(args.key))
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = String(args.value)
        target.is_default = false
      }
    }
    if (cmd === 'reset_setting' && args) {
      setCalls.push(`reset:${String(args.key)}`)
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = target.default_value
        target.is_default = true
      }
    }
    return undefined
  })
})

/** Put workspaces on this device and open one. */
function have(added: string[], current = 'learn') {
  store.find((e) => e.key === 'workspace.added')!.current_value = JSON.stringify(added)
  store.find((e) => e.key === 'workspace.current')!.current_value = current
}
const saved = (key: string) => JSON.parse(store.find((e) => e.key === key)!.current_value)

describe('NavigationPersonalizationPanel regressions', () => {
  it('limits Home edits and resets to the mobile tabs setting', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { default: Panel } = await import('../NavigationPersonalizationPanel.vue')
    const wrapper = mount(Panel, { props: { workspace: 'learn', mobileOnly: true }, global: { plugins: [i18n] } })
    expect(wrapper.find('#nav-landing-select').exists()).toBe(false)
    await wrapper.get('[data-testid="mobile-remove-home"]').trigger('click')
    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    await wrapper.get('[data-testid="nav-reset-btn"]').trigger('click')
    await flushPromises()
    expect(setCalls).toEqual(['nav.mobile_tabs', 'reset:nav.mobile_tabs'])
    wrapper.unmount()
  })

  it('loads late saved pins without replacing an unsaved mobile edit', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    const { default: Panel } = await import('../NavigationPersonalizationPanel.vue')
    const pins = store.find(entry => entry.key === 'nav.topbar_pinned')!
    pins.current_value = JSON.stringify({ learn: ['discussions'] })
    pins.is_default = false
    const wrapper = mount(Panel, { props: { workspace: 'learn' }, global: { plugins: [i18n] } })
    await wrapper.get('[data-testid="mobile-remove-home"]').trigger('click')
    await useSettings().initialize()
    await flushPromises()
    expect(wrapper.get('[data-testid="topbar-pin-discussions"]').attributes('aria-pressed')).toBe('true')
    expect(wrapper.find('[data-testid="mobile-active-item-home"]').exists()).toBe(false)
    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    expect(setCalls).toEqual(['nav.mobile_tabs'])
    wrapper.unmount()
  })

  it('supports accessible move buttons, removing Home, adding Discussions, saving without unrelated writes, undoing, and profile lock clearing', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { default: NavigationPersonalizationPanel } = await import('../NavigationPersonalizationPanel.vue')

    const wrapper = mount(NavigationPersonalizationPanel, { props: { workspace: 'learn' }, global: { plugins: [i18n] } })

    const activeIds = () =>
      wrapper.findAll('[data-testid^="mobile-active-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('mobile-active-item-', ''),
      )
    expect(activeIds()).toEqual(['home', 'learn', 'goals', 'live', 'more'])

    await wrapper.get('[data-testid="mobile-remove-home"]').trigger('click')
    await wrapper.get('[data-testid="mobile-up-live"]').trigger('click')
    await wrapper.get('[data-testid="mobile-add-discussions"]').trigger('click')
    expect(activeIds()).toEqual(['learn', 'live', 'goals', 'discussions', 'more'])

    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    // Only nav.mobile_tabs changed — no unrelated desktop/topbar/landing writes!
    expect(setCalls).toEqual(['nav.mobile_tabs'])
    const savedRaw = store.find((e) => e.key === 'nav.mobile_tabs')!.current_value
    expect(JSON.parse(savedRaw).learn).toEqual(['learn', 'live', 'goals', 'discussions', 'more'])

    // Undo restores previous saved state.
    await wrapper.get('[data-testid="nav-undo-btn"]').trigger('click')
    await flushPromises()
    expect(activeIds()).toEqual(['home', 'learn', 'goals', 'live', 'more'])

    // Save error preserves dirty draft and surfaces alert.
    await wrapper.get('[data-testid="mobile-remove-home"]').trigger('click')
    failNextSet = true
    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid="nav-save-error"]').text()).toContain('disk busy')
    expect(activeIds()).toEqual(['learn', 'goals', 'live', 'more'])

    // Profile lock clears error and undo state.
    mocks.profileLockedCallbacks.forEach((cb) => cb())
    await nextTick()
    expect(wrapper.find('[data-testid="nav-save-error"]').exists()).toBe(false)
    wrapper.unmount()
  }, 15000)

  it('edits one workspace without touching another, and reset puts its defaults back', async () => {
    have(['teach', 'family'])
    store.find((e) => e.key === 'nav.mobile_tabs')!.current_value = JSON.stringify({
      learn: ['home', 'goals', 'more'],
      teach: ['ws:learn', 'instructor-inbox', 'instructor-courses', 'more'],
    })
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { accentFor, setAccentFor } = await import('@/composables/useAppearance')
    const { default: NavigationPersonalizationPanel } = await import('../NavigationPersonalizationPanel.vue')
    const wrapper = mount(NavigationPersonalizationPanel, { props: { workspace: 'teach' }, global: { plugins: [i18n] } })
    const activeIds = () =>
      wrapper.findAll('[data-testid^="mobile-active-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('mobile-active-item-', ''),
      )
    expect(activeIds()).toEqual(['ws:learn', 'instructor-inbox', 'instructor-courses', 'more'])
    // Learn is the way back, so it cannot be moved or removed.
    expect(wrapper.find('[data-testid="mobile-remove-ws:learn"]').exists()).toBe(false)
    expect(wrapper.get('[data-testid="mobile-active-item-ws:learn"]').text()).toContain('Always first')
    expect(wrapper.get('[data-testid="mobile-up-instructor-inbox"]').attributes('disabled')).toBeDefined()
    // The skill graph belongs to Learn.
    expect(wrapper.find('[data-testid="desktop-item-skill_graph"]').exists()).toBe(false)

    setDelayMs = 15
    await wrapper.get('[data-testid="mobile-add-classrooms"]').trigger('click')
    await wrapper.get('[data-testid="desktop-toggle-instructor-ai"]').trigger('click')
    await wrapper.get('[data-testid="topbar-pin-instructor-inbox"]').trigger('click')
    await wrapper.get('[data-testid="nav-landing-select"]').setValue('/instructor/inbox')
    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    await new Promise((r) => setTimeout(r, 100))
    await flushPromises()
    setDelayMs = 0
    await setAccentFor('teach', 'rose')

    expect(saved('nav.mobile_tabs')).toEqual({
      learn: ['home', 'goals', 'more'],
      teach: ['ws:learn', 'instructor-inbox', 'instructor-courses', 'classrooms', 'more'],
    })
    expect(saved('nav.desktop_layout').teach.hidden).toContain('instructor-ai')
    expect(saved('nav.topbar_pinned')).toEqual({ teach: ['instructor-inbox'] })
    expect(saved('nav.start_pages_desktop')).toEqual({ teach: '/instructor/inbox' })
    expect([accentFor('teach'), accentFor('learn'), accentFor('family')]).toEqual(['rose', 'indigo', 'teal'])

    expect(wrapper.get('[data-testid="nav-reset-btn"]').text()).toBe('Reset Teach')
    await wrapper.get('[data-testid="nav-reset-btn"]').trigger('click')
    await flushPromises()
    expect(activeIds()).toEqual(['ws:learn', 'instructor-dashboard', 'instructor-courses', 'instructor-inbox', 'more'])
    expect(saved('nav.mobile_tabs')).toEqual({ learn: ['home', 'goals', 'more'] })
    expect(accentFor('teach')).toBe('amber')

    // Undo brings back everything the reset replaced, the highlight included.
    await wrapper.get('[data-testid="nav-undo-btn"]').trigger('click')
    await flushPromises()
    expect(activeIds()).toEqual(['ws:learn', 'instructor-inbox', 'instructor-courses', 'classrooms', 'more'])
    expect(accentFor('teach')).toBe('rose')
    wrapper.unmount()
  }, 15000)

  it('supports touch/pointer drag handles for cross-list swap at 5-tab capacity, pointercancel abort, and desktop reorder', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { default: NavigationPersonalizationPanel } = await import('../NavigationPersonalizationPanel.vue')

    const wrapper = mount(NavigationPersonalizationPanel, { props: { workspace: 'learn' }, attachTo: document.body, global: { plugins: [i18n] } })

    const activeIds = () =>
      wrapper.findAll('[data-testid^="mobile-active-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('mobile-active-item-', ''),
      )
    const desktopIds = () =>
      wrapper.findAll('[data-testid^="desktop-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('desktop-item-', ''),
      )

    // Stub bounding boxes so jsdom hit-testing locates drop targets cleanly.
    const liveRow = wrapper.get('[data-testid="mobile-active-item-live"]').element as HTMLElement
    vi.spyOn(liveRow, 'getBoundingClientRect').mockReturnValue({
      left: 10, right: 200, top: 100, bottom: 140, width: 190, height: 40, x: 10, y: 100, toJSON: () => ({}),
    })

    // Cross-list swap at 5-tab capacity: drag Discussions handle onto Live.
    const discHandle = wrapper.get('[data-testid="mobile-avail-drag-handle-discussions"]').element as HTMLElement
    discHandle.dispatchEvent(new PointerEvent('pointerdown', { clientX: 300, clientY: 120, pointerId: 1, bubbles: true }))
    window.dispatchEvent(new PointerEvent('pointermove', { clientX: 100, clientY: 120, pointerId: 1 }))
    window.dispatchEvent(new PointerEvent('pointerup', { clientX: 100, clientY: 120, pointerId: 1 }))
    await nextTick()
    expect(activeIds()).toEqual(['home', 'learn', 'goals', 'discussions', 'more'])

    // pointercancel aborts without mutating draft.
    const homeHandle = wrapper.get('[data-testid="mobile-drag-handle-home"]').element as HTMLElement
    homeHandle.dispatchEvent(new PointerEvent('pointerdown', { clientX: 50, clientY: 20, pointerId: 2, bubbles: true }))
    window.dispatchEvent(new PointerEvent('pointermove', { clientX: 100, clientY: 120, pointerId: 2 }))
    window.dispatchEvent(new PointerEvent('pointercancel', { clientX: 100, clientY: 120, pointerId: 2 }))
    await nextTick()
    expect(activeIds()).toEqual(['home', 'learn', 'goals', 'discussions', 'more'])

    // Desktop pointer drag reorder: drag Goals onto Home.
    const homeDesktopRow = wrapper.get('[data-testid="desktop-item-home"]').element as HTMLElement
    vi.spyOn(homeDesktopRow, 'getBoundingClientRect').mockReturnValue({
      left: 10, right: 200, top: 300, bottom: 340, width: 190, height: 40, x: 10, y: 300, toJSON: () => ({}),
    })
    const goalsDesktopHandle = wrapper.get('[data-testid="desktop-drag-handle-goals"]').element as HTMLElement
    goalsDesktopHandle.dispatchEvent(new PointerEvent('pointerdown', { clientX: 50, clientY: 500, pointerId: 3, bubbles: true }))
    window.dispatchEvent(new PointerEvent('pointermove', { clientX: 100, clientY: 320, pointerId: 3 }))
    window.dispatchEvent(new PointerEvent('pointerup', { clientX: 100, clientY: 320, pointerId: 3 }))
    await nextTick()
    expect(desktopIds()[0]).toBe('goals')

    wrapper.unmount()
  }, 15000)

  it('verifies More deep link, pinned vs unpinned reactive updates, and Guardian query-tab active states', async () => {
    have(['family'])
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { useWorkspace } = await import('@/composables/useWorkspace')
    const { default: MobileTabBar } = await import('@/components/layout/MobileTabBar.vue')
    const { default: More } = await import('@/pages/More.vue')

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }],
    })
    await router.push('/more')

    // The first workspace added takes Live's place; Discussions, Community and Live are in More.
    const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
    const more = mount(More, { global: { plugins: [i18n, router] } })
    expect(bar.findAll('button').map((b) => b.text())).toEqual(['Home', 'Courses', 'Goals', 'Family', 'More'])
    expect(more.find('[data-testid="more-card-live"]').exists()).toBe(true)
    expect(more.find('[data-testid="more-workspace-family"]').exists()).toBe(true)
    expect(more.find('[data-testid="more-card-discussions"]').exists()).toBe(true)
    expect(more.find('[data-testid="more-card-community"]').exists()).toBe(true)
    expect(more.find('[data-testid="more-card-home"]').exists()).toBe(false)

    // Deep link from More to this workspace's own page.
    await more.get('[data-testid="more-customize-btn"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.fullPath).toBe('/settings/workspaces/learn')

    // Family: Learn first, then its own tabs, each its own page state.
    useWorkspace().open('family')
    await nextTick()
    expect(bar.findAll('button').map((b) => b.text())).toEqual(['Learn', 'Children', 'Planner', 'Alerts', 'More'])

    await router.push('/guardian?tab=planner')
    await nextTick()
    expect(bar.get('[data-testid="mobile-tab-guardian-family"]').attributes('aria-current')).toBe('page')
    expect(bar.get('[data-testid="mobile-tab-ws:learn"]').attributes('aria-current')).toBeUndefined()
    expect(bar.get('[data-testid="mobile-tab-guardian-children"]').attributes('aria-current')).toBeUndefined()

    await router.push('/guardian?tab=alerts')
    await nextTick()
    expect(bar.get('[data-testid="mobile-tab-guardian-alerts"]').attributes('aria-current')).toBe('page')
    expect(bar.get('[data-testid="mobile-tab-guardian-family"]').attributes('aria-current')).toBeUndefined()

    more.unmount()
    bar.unmount()
  }, 15000)

  it('gives the raised Ask tab the centre place by default and moves Goals to More', async () => {
    store.find((e) => e.key === 'ui.chat_entry')!.current_value = 'tab'
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { useChatEntry } = await import('@/composables/useDisplayChoices')
    const { default: MobileTabBar } = await import('@/components/layout/MobileTabBar.vue')
    const { default: More } = await import('@/pages/More.vue')
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }],
    })
    await router.push('/home')

    const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
    const more = mount(More, { global: { plugins: [i18n, router] } })
    expect(bar.findAll('nav button').map((b) => b.text())).toEqual(['Home', 'Courses', 'Live', 'More'])
    const ask = bar.get('[data-testid="mobile-tab-ask"]')
    expect(ask.attributes('aria-haspopup')).toBe('dialog')
    expect(ask.attributes('aria-label')).toBe('Ask')
    expect(more.find('[data-testid="more-card-goals"]').exists()).toBe(true)

    // Choosing the floating button hands the free place back to Goals.
    useChatEntry().value = 'floating'
    await flushPromises()
    expect(bar.findAll('button').map((b) => b.text())).toEqual(['Home', 'Courses', 'Goals', 'Live', 'More'])
    expect(bar.find('[data-testid="mobile-tab-ask"]').exists()).toBe(false)

    more.unmount()
    bar.unmount()
  }, 15000)

  it('keeps the Ask button to Learn; the other bars lead with the way back', async () => {
    store.find((e) => e.key === 'ui.chat_entry')!.current_value = 'tab'
    have(['teach', 'family', 'hiring'], 'family')
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { useNavigationLayout } = await import('@/composables/useNavigationLayout')
    const { useWorkspace } = await import('@/composables/useWorkspace')
    const { default: MobileTabBar } = await import('@/components/layout/MobileTabBar.vue')
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }],
    })
    await router.push('/guardian')
    const nav = useNavigationLayout()
    const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
    const tabIds = () => bar.findAll('button').map((b) => b.attributes('data-testid'))

    // Family: no Ask button, Alerts keeps its place.
    expect(nav.askTabChosen.value).toBe(true)
    expect(nav.askTab.value).toBe(false)
    expect(tabIds()).toEqual([
      'mobile-tab-ws:learn', 'mobile-tab-guardian-children', 'mobile-tab-guardian-family',
      'mobile-tab-guardian-alerts', 'mobile-tab-more',
    ])

    useWorkspace().open('teach')
    await flushPromises()
    expect(nav.askTab.value).toBe(false)
    expect(tabIds()).toEqual([
      'mobile-tab-ws:learn', 'mobile-tab-instructor-dashboard', 'mobile-tab-instructor-courses', 'mobile-tab-instructor-inbox', 'mobile-tab-more',
    ])

    useWorkspace().open('hiring')
    await flushPromises()
    expect(tabIds()).toEqual(['mobile-tab-ws:learn', 'mobile-tab-interviews', 'mobile-tab-more'])

    useWorkspace().open('learn')
    await flushPromises()
    expect(nav.askTab.value).toBe(true)
    expect(tabIds()).toEqual(['mobile-tab-home', 'mobile-tab-learn', 'mobile-tab-ws:teach', 'mobile-tab-more', 'mobile-tab-ask'])

    bar.unmount()
  }, 15000)
})
