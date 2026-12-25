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
import enGuardian from '@/locales/en/guardian.json'
import type { SettingEntry } from '@/composables/useSettings'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<() => Promise<() => void>>(),
  mode: { value: 'learner' as 'learner' | 'instructor' | 'guardian' },
  isInstructor: { value: false },
  isParent: { value: false },
  profileLockedCallbacks: [] as (() => void)[],
  sessionToken: { value: 1 },
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@/composables/useProfiles', () => ({
  onProfileLocked: (cb: () => void) => {
    mocks.profileLockedCallbacks.push(cb)
  },
}))
vi.mock('@/composables/profileSession', () => ({
  getProfileSessionToken: () => mocks.sessionToken.value,
}))
vi.mock('@/composables/useMode', () => {
  const modeRef = ref<'learner' | 'instructor' | 'guardian'>('learner')
  return {
    __setMockMode: (m: 'learner' | 'instructor' | 'guardian') => {
      mocks.mode.value = m
      modeRef.value = m
    },
    useMode: () => ({
      mode: computed(() => modeRef.value),
      isInstructorMode: computed(() => modeRef.value === 'instructor'),
      isGuardianMode: computed(() => modeRef.value === 'guardian'),
      availableModes: computed(() => {
        const out: ('learner' | 'instructor' | 'guardian')[] = ['learner']
        if (mocks.isInstructor.value) out.push('instructor')
        if (mocks.isParent.value) out.push('guardian')
        return out
      }),
      canSwitchModes: computed(() => mocks.isInstructor.value || mocks.isParent.value),
      setMode: async (next: 'learner' | 'instructor' | 'guardian') => {
        mocks.mode.value = next
        modeRef.value = next
      },
    }),
  }
})
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    isInstructor: computed(() => mocks.isInstructor.value),
    isParent: computed(() => mocks.isParent.value),
    staffCourses: ref([]),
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
    { key: 'nav.topbar_pinned', scope: 'sync', category: 'Navigation', label: '', description: '', kind: 'json', default_value: '[]', current_value: '[]', is_default: true },
    { key: 'nav.landing_page_desktop', scope: 'sync', category: 'Navigation', label: '', description: '', kind: 'string', default_value: 'auto', current_value: 'auto', is_default: true },
    { key: 'guardian.start_screen', scope: 'sync', category: 'Guardian', label: '', description: '', kind: 'string', default_value: 'notebooks', current_value: 'notebooks', is_default: true },
    // A floating chat button leaves all five tab places to customise; the
    // raised Ask tab (the default) is covered on its own below.
    { key: 'ui.chat_entry', scope: 'sync', category: 'Appearance', label: '', description: '', kind: 'string', default_value: 'tab', current_value: 'floating', is_default: false },
  ]
}

beforeEach(() => {
  vi.resetModules()
  mocks.mode.value = 'learner'
  mocks.isInstructor.value = false
  mocks.isParent.value = false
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

describe('NavigationPersonalizationPanel regressions', () => {
  it('limits Home edits and resets to the mobile tabs setting', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { default: Panel } = await import('../NavigationPersonalizationPanel.vue')
    const wrapper = mount(Panel, { props: { mobileOnly: true }, global: { plugins: [i18n] } })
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
    pins.current_value = JSON.stringify({ learner: ['discussions'] })
    pins.is_default = false
    const wrapper = mount(Panel, { global: { plugins: [i18n] } })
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

    const wrapper = mount(NavigationPersonalizationPanel, { global: { plugins: [i18n] } })

    const activeIds = () =>
      wrapper.findAll('[data-testid^="mobile-active-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('mobile-active-item-', ''),
      )
    expect(activeIds()).toEqual(['home', 'goals', 'classrooms', 'tutoring', 'more'])

    await wrapper.get('[data-testid="mobile-remove-home"]').trigger('click')
    await wrapper.get('[data-testid="mobile-up-tutoring"]').trigger('click')
    await wrapper.get('[data-testid="mobile-add-discussions"]').trigger('click')
    expect(activeIds()).toEqual(['goals', 'tutoring', 'classrooms', 'discussions', 'more'])

    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    // Only nav.mobile_tabs changed — no unrelated desktop/topbar/landing writes!
    expect(setCalls).toEqual(['nav.mobile_tabs'])
    const savedRaw = store.find((e) => e.key === 'nav.mobile_tabs')!.current_value
    expect(JSON.parse(savedRaw).learner).toEqual(['goals', 'tutoring', 'classrooms', 'discussions', 'more'])

    // Undo restores previous saved state.
    await wrapper.get('[data-testid="nav-undo-btn"]').trigger('click')
    await flushPromises()
    expect(activeIds()).toEqual(['home', 'goals', 'classrooms', 'tutoring', 'more'])

    // Save error preserves dirty draft and surfaces alert.
    await wrapper.get('[data-testid="mobile-remove-home"]').trigger('click')
    failNextSet = true
    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    expect(wrapper.get('[data-testid="nav-save-error"]').text()).toContain('disk busy')
    expect(activeIds()).toEqual(['goals', 'classrooms', 'tutoring', 'more'])

    // Profile lock clears error and undo state.
    mocks.profileLockedCallbacks.forEach((cb) => cb())
    await nextTick()
    expect(wrapper.find('[data-testid="nav-save-error"]').exists()).toBe(false)
    wrapper.unmount()
  }, 15000)

  it('loads actual persisted inactive-role configs, saves multiple fields simultaneously without watch overwrite, and scopes undo per role', async () => {
    mocks.isInstructor.value = true
    mocks.isParent.value = true
    store.find((e) => e.key === 'nav.mobile_tabs')!.current_value = JSON.stringify({
      instructor: ['instructor-inbox', 'instructor-courses', 'instructor-team', 'more'],
    })
    store.find((e) => e.key === 'nav.mobile_tabs')!.is_default = false

    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { default: NavigationPersonalizationPanel } = await import('../NavigationPersonalizationPanel.vue')

    const wrapper = mount(NavigationPersonalizationPanel, { global: { plugins: [i18n] } })

    const activeIds = () =>
      wrapper.findAll('[data-testid^="mobile-active-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('mobile-active-item-', ''),
      )

    // Switch to inactive instructor role: must load saved config, NOT defaults!
    await wrapper.get('[data-testid="nav-role-instructor"]').trigger('click')
    expect(activeIds()).toEqual(['instructor-inbox', 'instructor-courses', 'instructor-team', 'more'])

    // Mutate mobile tabs + desktop hidden + topbar pin + landing page simultaneously with delayed awaits.
    setDelayMs = 15
    await wrapper.get('[data-testid="mobile-add-instructor-dashboard"]').trigger('click')
    await wrapper.get('[data-testid="desktop-toggle-community"]').trigger('click')
    await wrapper.get('[data-testid="topbar-pin-instructor-inbox"]').trigger('click')
    await wrapper.get('[data-testid="nav-landing-select"]').setValue('/instructor/inbox')

    await wrapper.get('[data-testid="nav-save-btn"]').trigger('click')
    await flushPromises()
    await new Promise((r) => setTimeout(r, 100))
    await flushPromises()

    expect(JSON.parse(store.find((e) => e.key === 'nav.mobile_tabs')!.current_value).instructor).toEqual([
      'instructor-inbox', 'instructor-courses', 'instructor-team', 'instructor-dashboard', 'more',
    ])
    expect(JSON.parse(store.find((e) => e.key === 'nav.desktop_layout')!.current_value).instructor.hidden).toEqual(['community'])
    expect(JSON.parse(store.find((e) => e.key === 'nav.topbar_pinned')!.current_value).instructor).toEqual(['instructor-inbox'])
    expect(store.find((e) => e.key === 'nav.landing_page_desktop')!.current_value).toBe('/instructor/inbox')

    // Undo button is visible for instructor, but switching to learner hides instructor's undo!
    expect(wrapper.find('[data-testid="nav-undo-btn"]').exists()).toBe(true)
    await wrapper.get('[data-testid="nav-role-learner"]').trigger('click')
    expect(wrapper.find('[data-testid="nav-undo-btn"]').exists()).toBe(false)
    wrapper.unmount()
  }, 15000)

  it('supports touch/pointer drag handles for cross-list swap at 5-tab capacity, pointercancel abort, and desktop reorder', async () => {
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { default: NavigationPersonalizationPanel } = await import('../NavigationPersonalizationPanel.vue')

    const wrapper = mount(NavigationPersonalizationPanel, { attachTo: document.body, global: { plugins: [i18n] } })

    const activeIds = () =>
      wrapper.findAll('[data-testid^="mobile-active-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('mobile-active-item-', ''),
      )
    const desktopIds = () =>
      wrapper.findAll('[data-testid^="desktop-item-"]').map((el) =>
        el.attributes('data-testid')!.replace('desktop-item-', ''),
      )

    // Stub bounding boxes so jsdom hit-testing locates drop targets cleanly.
    const classroomsRow = wrapper.get('[data-testid="mobile-active-item-classrooms"]').element as HTMLElement
    vi.spyOn(classroomsRow, 'getBoundingClientRect').mockReturnValue({
      left: 10, right: 200, top: 100, bottom: 140, width: 190, height: 40, x: 10, y: 100, toJSON: () => ({}),
    })

    // Cross-list swap at 5-tab capacity: drag Discussions handle onto Classrooms.
    const discHandle = wrapper.get('[data-testid="mobile-avail-drag-handle-discussions"]').element as HTMLElement
    discHandle.dispatchEvent(new PointerEvent('pointerdown', { clientX: 300, clientY: 120, pointerId: 1, bubbles: true }))
    window.dispatchEvent(new PointerEvent('pointermove', { clientX: 100, clientY: 120, pointerId: 1 }))
    window.dispatchEvent(new PointerEvent('pointerup', { clientX: 100, clientY: 120, pointerId: 1 }))
    await nextTick()
    expect(activeIds()).toEqual(['home', 'goals', 'discussions', 'tutoring', 'more'])

    // pointercancel aborts without mutating draft.
    const homeHandle = wrapper.get('[data-testid="mobile-drag-handle-home"]').element as HTMLElement
    homeHandle.dispatchEvent(new PointerEvent('pointerdown', { clientX: 50, clientY: 20, pointerId: 2, bubbles: true }))
    window.dispatchEvent(new PointerEvent('pointermove', { clientX: 100, clientY: 120, pointerId: 2 }))
    window.dispatchEvent(new PointerEvent('pointercancel', { clientX: 100, clientY: 120, pointerId: 2 }))
    await nextTick()
    expect(activeIds()).toEqual(['home', 'goals', 'discussions', 'tutoring', 'more'])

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
    mocks.isParent.value = true
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const modeMod = (await import('@/composables/useMode')) as unknown as {
      __setMockMode: (m: 'learner' | 'instructor' | 'guardian') => void
    }
    const { default: MobileTabBar } = await import('@/components/layout/MobileTabBar.vue')
    const { default: More } = await import('@/pages/More.vue')

    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }],
    })
    await router.push('/more')

    // Learner defaults: Discussions & Community in More, Home/Goals/Classes/Tutoring/More in tab bar.
    const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
    const more = mount(More, { global: { plugins: [i18n, router] } })
    expect(bar.findAll('button').map((b) => b.text())).toEqual(['Home', 'Goals', 'Classes', 'Tutoring', 'More'])
    expect(more.find('[data-testid="more-card-discussions"]').exists()).toBe(true)
    expect(more.find('[data-testid="more-card-community"]').exists()).toBe(true)
    expect(more.find('[data-testid="more-card-home"]').exists()).toBe(false)

    // Deep link from More to Personalization > Navigation.
    await more.get('[data-testid="more-customize-btn"]').trigger('click')
    await flushPromises()
    expect(router.currentRoute.value.fullPath).toBe('/settings/personalization?group=navigation')

    // Switch to Guardian surface: Family, Children, Progress, Alerts, More with distinct query active states.
    modeMod.__setMockMode('guardian')
    await nextTick()
    expect(bar.findAll('button').map((b) => b.text())).toEqual(['Planner', 'Children', 'Progress', 'Alerts', 'More'])

    await router.push('/guardian?tab=progress')
    await nextTick()
    expect(bar.get('[data-testid="mobile-tab-guardian-progress"]').attributes('aria-current')).toBe('page')
    expect(bar.get('[data-testid="mobile-tab-guardian-family"]').attributes('aria-current')).toBeUndefined()
    expect(bar.get('[data-testid="mobile-tab-guardian-children"]').attributes('aria-current')).toBeUndefined()

    await router.push('/guardian?tab=alerts')
    await nextTick()
    expect(bar.get('[data-testid="mobile-tab-guardian-alerts"]').attributes('aria-current')).toBe('page')
    expect(bar.get('[data-testid="mobile-tab-guardian-progress"]').attributes('aria-current')).toBeUndefined()

    more.unmount()
    bar.unmount()
  }, 15000)

  it('gives the raised Ask tab the centre place by default and moves Goals to More', async () => {
    store.find((e) => e.key === 'ui.chat_entry')!.current_value = 'tab'
    const modeMod = (await import('@/composables/useMode')) as unknown as {
      __setMockMode: (m: 'learner' | 'instructor' | 'guardian') => void
    }
    modeMod.__setMockMode('learner')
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
    expect(bar.findAll('button').map((b) => b.text())).toEqual(['Home', 'Classes', 'Ask', 'Tutoring', 'More'])
    expect(bar.get('[data-testid="mobile-tab-ask"]').attributes('aria-haspopup')).toBe('dialog')
    expect(more.find('[data-testid="more-card-goals"]').exists()).toBe(true)

    // Choosing the floating button hands the centre place back to Goals.
    useChatEntry().value = 'floating'
    await flushPromises()
    expect(bar.findAll('button').map((b) => b.text())).toEqual(['Home', 'Goals', 'Classes', 'Tutoring', 'More'])
    expect(bar.find('[data-testid="mobile-tab-ask"]').exists()).toBe(false)

    more.unmount()
    bar.unmount()
  }, 15000)

  it('keeps the Ask tab to the learner bar; instructor and guardian bars match their defaults', async () => {
    store.find((e) => e.key === 'ui.chat_entry')!.current_value = 'tab'
    mocks.isInstructor.value = true
    mocks.isParent.value = true
    const modeMod = (await import('@/composables/useMode')) as unknown as {
      __setMockMode: (m: 'learner' | 'instructor' | 'guardian') => void
    }
    modeMod.__setMockMode('guardian')
    const { useSettings } = await import('@/composables/useSettings')
    await useSettings().initialize()
    const { useNavigationLayout } = await import('@/composables/useNavigationLayout')
    const { default: MobileTabBar } = await import('@/components/layout/MobileTabBar.vue')
    const router = createRouter({
      history: createMemoryHistory(),
      routes: [{ path: '/:pathMatch(.*)*', component: { render: () => null } }],
    })
    await router.push('/guardian')
    const nav = useNavigationLayout()
    const bar = mount(MobileTabBar, { global: { plugins: [i18n, router] } })
    const tabIds = () => bar.findAll('button').map((b) => b.attributes('data-testid'))

    // Guardian: no Ask tab, Alerts keeps its place.
    expect(nav.askTabChosen.value).toBe(true)
    expect(nav.askTab.value).toBe(false)
    expect(tabIds()).toEqual([
      'mobile-tab-guardian-family', 'mobile-tab-guardian-children', 'mobile-tab-guardian-progress',
      'mobile-tab-guardian-alerts', 'mobile-tab-more',
    ])

    modeMod.__setMockMode('instructor')
    await flushPromises()
    expect(nav.askTab.value).toBe(false)
    expect(tabIds()).toEqual([
      'mobile-tab-instructor-dashboard', 'mobile-tab-instructor-courses', 'mobile-tab-instructor-inbox', 'mobile-tab-more',
    ])

    modeMod.__setMockMode('learner')
    await flushPromises()
    expect(nav.askTab.value).toBe(true)
    expect(tabIds()).toEqual(['mobile-tab-home', 'mobile-tab-classrooms', 'mobile-tab-ask', 'mobile-tab-tutoring', 'mobile-tab-more'])

    bar.unmount()
  }, 15000)
})
