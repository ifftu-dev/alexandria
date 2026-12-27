import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import type { SettingEntry } from '../useSettings'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, callback: () => Promise<void>) => Promise<() => void>>(),
  isInstructorMode: { value: false },
  isInstructor: { value: false },
  isParent: { value: false },
  platform: 'desktop' as 'desktop' | 'mobile',
}))

vi.mock('../usePlatform', () => ({ customizationPlatform: () => mocks.platform }))
vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('../useMode', () => ({
  useMode: () => ({
    isInstructorMode: ref(mocks.isInstructorMode.value),
  }),
}))
vi.mock('../useAccountStatus', () => ({
  useAccountStatus: () => ({
    isInstructor: ref(mocks.isInstructor.value),
    isParent: ref(mocks.isParent.value),
  }),
}))

function makeEntry(overrides: Partial<SettingEntry> & { key: string }): SettingEntry {
  return {
    scope: 'sync',
    category: 'Appearance',
    label: overrides.key,
    description: '',
    kind: 'string',
    default_value: '',
    current_value: '',
    is_default: true,
    ...overrides,
  }
}

function buildRegistry(): SettingEntry[] {
  return [
    makeEntry({ key: 'ui.theme', default_value: 'system', current_value: 'system' }),
    makeEntry({ key: 'ui.accent', default_value: 'indigo', current_value: 'indigo' }),
    makeEntry({ key: 'ui.density', scope: 'device', default_value: 'comfortable', current_value: 'comfortable' }),
    makeEntry({ key: 'ui.dark_depth', scope: 'device', default_value: 'pitch', current_value: 'pitch' }),
    makeEntry({ key: 'ui.font_scale', scope: 'device', default_value: 'md', current_value: 'md' }),
    makeEntry({ key: 'ui.high_contrast', scope: 'device', kind: 'bool', default_value: 'false', current_value: 'false' }),
    makeEntry({ key: 'guardian.high_contrast', scope: 'device', kind: 'bool', category: 'Guardian', default_value: 'false', current_value: 'false' }),
    makeEntry({ key: 'ui.reduce_transparency', scope: 'device', kind: 'bool', default_value: 'false', current_value: 'false' }),
    makeEntry({ key: 'settings.favorites', kind: 'json', category: 'Settings', default_value: '[]', current_value: '[]' }),
    makeEntry({ key: 'settings.view_tier', scope: 'device', category: 'Settings', default_value: 'essentials', current_value: 'essentials' }),
    makeEntry({ key: 'nav.mobile_tabs', kind: 'json', category: 'Navigation', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'nav.desktop_layout', kind: 'json', category: 'Navigation', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'nav.topbar_pinned', kind: 'json', category: 'Navigation', default_value: '[]', current_value: '[]' }),
    makeEntry({ key: 'nav.landing_page_desktop', default_value: 'auto', current_value: 'auto' }),
    makeEntry({ key: 'nav.landing_page_mobile', default_value: 'auto', current_value: 'auto' }),
    makeEntry({ key: 'ui.home_card_layout', default_value: 'row', current_value: 'row' }),
    makeEntry({ key: 'ui.home_card_layout_desktop', default_value: 'row', current_value: 'row' }),
    makeEntry({ key: 'ui.home_card_layout_mobile', default_value: 'row', current_value: 'row' }),
    makeEntry({ key: 'dashboard.widget_config_desktop', kind: 'json', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'dashboard.widget_config_mobile', kind: 'json', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'nav.landing_page', scope: 'device', category: 'Navigation', default_value: 'auto', current_value: 'auto' }),
    makeEntry({
      key: 'dashboard.widget_config',
      kind: 'json',
      category: 'Dashboard',
      default_value: '{}',
      current_value: '{}',
    }),
    makeEntry({ key: 'workspaces.list', kind: 'json', category: 'Workspaces', default_value: '[]', current_value: '[]' }),
    makeEntry({ key: 'workspaces.active_id', scope: 'device', category: 'Workspaces', default_value: 'all', current_value: 'all' }),
    makeEntry({ key: 'guardian.start_screen', category: 'Guardian', default_value: 'notebooks', current_value: 'notebooks' }),
    makeEntry({ key: 'instructor.graph_prefs', kind: 'json', category: 'Skill graph', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'cardano.chain_endpoint', scope: 'device', category: 'Cardano', default_value: '', current_value: '' }),
    makeEntry({ key: 'sync.restored_local_hold', scope: 'device', kind: 'json', category: 'Sync', default_value: '[]', current_value: '["ui.theme"]', is_default: false }),
    makeEntry({ key: 'sync.pending_conflicts', scope: 'device', kind: 'json', category: 'Sync', default_value: '[]', current_value: '[{"key":"ui.accent"}]', is_default: false }),
    makeEntry({ key: 'automation.review_queue', scope: 'device', kind: 'json', category: 'Automation', default_value: '[]', current_value: '[{"id":"draft-1"}]', is_default: false }),
    makeEntry({ key: 'automation.consumed_keys', scope: 'device', kind: 'json', category: 'Automation', default_value: '[]', current_value: '["slot-1"]', is_default: false }),
    makeEntry({ key: 'privacy.credential_disclosure_history', scope: 'device', kind: 'json', category: 'Privacy', default_value: '[]', current_value: '[{"id":"disc-1"}]', is_default: false }),
    makeEntry({ key: 'privacy.credential_stopped_ids', scope: 'sync', kind: 'json', category: 'Privacy', default_value: '[]', current_value: '["cred-1"]', is_default: false }),
  ]
}

let store: SettingEntry[] = []

beforeEach(() => {
  vi.resetModules()
  document.documentElement.removeAttribute('data-accent')
  document.documentElement.removeAttribute('data-density')
  document.documentElement.removeAttribute('data-font-scale')
  document.documentElement.removeAttribute('data-contrast')
  document.documentElement.removeAttribute('data-reduce-transparency')
  mocks.isInstructorMode.value = false
  mocks.isInstructor.value = false
  mocks.isParent.value = false
  mocks.platform = 'desktop'

  store = buildRegistry()
  mocks.listen.mockReset().mockResolvedValue(() => {})
  mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
    if (cmd === 'list_settings') return store.map((e) => ({ ...e }))
    if (cmd === 'set_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = String(args.value)
        target.is_default = false
      }
      return undefined
    }
    if (cmd === 'reset_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = target.default_value
        target.is_default = true
      }
      return undefined
    }
    if (cmd === 'reset_settings_bulk' && args) {
      const keys = Array.isArray(args.keys) ? (args.keys as string[]) : []
      const reset_keys: string[] = []
      const undo_snapshot: { key: string; previous_value: string; previous_updated_at: string | null }[] = []
      for (const key of keys) {
        const target = store.find((e) => e.key === key)
        if (target && !target.is_default) {
          undo_snapshot.push({ key, previous_value: target.current_value, previous_updated_at: null })
          target.current_value = target.default_value
          target.is_default = true
          reset_keys.push(key)
        }
      }
      return {
        profile_id: 'test-session',
        reset_keys,
        skipped_protected: [],
        skipped_forbidden: [],
        undo_snapshot,
      }
    }
    if (cmd === 'undo_settings_bulk_reset' && args) {
      const snapshot = Array.isArray(args.snapshot)
        ? (args.snapshot as { key: string; previous_value: string }[])
        : []
      const restored_keys: string[] = []
      for (const item of snapshot) {
        const target = store.find((e) => e.key === item.key)
        if (target) {
          target.current_value = item.previous_value
          target.is_default = false
          restored_keys.push(item.key)
        }
      }
      return {
        applied: true,
        restored_keys,
        stale_keys: [],
      }
    }
    return undefined
  })
})

describe('Area 01: Settings hub (tiers, roles, favorites, changed, source, reset + undo)', () => {
  it('filters role-gated settings, favorites, changed overrides, and supports reset + undo', async () => {
    const { useSettings } = await import('../useSettings')
    const { useSettingsHub, settingSource } = await import('../useSettingsHub')
    await useSettings().initialize()

    const hub = useSettingsHub()
    // Learner sees neither guardian.* nor instructor.* keys.
    expect(hub.visibleEntries.value.some((e) => e.key === 'guardian.start_screen')).toBe(false)
    expect(hub.visibleEntries.value.some((e) => e.key === 'instructor.graph_prefs')).toBe(false)

    // Override a synced setting and a device setting.
    await useSettings().setSetting('ui.accent', 'emerald')
    await useSettings().setSetting('ui.density', 'compact')
    expect(hub.changedCount.value).toBe(3)

    const accentEntry = hub.visibleEntries.value.find((e) => e.key === 'ui.accent')!
    const densityEntry = hub.visibleEntries.value.find((e) => e.key === 'ui.density')!
    expect(settingSource(accentEntry)).toBe('profile-sync')
    expect(settingSource(densityEntry)).toBe('profile-device')

    // Favorites
    await hub.toggleFavorite('ui.accent')
    expect(hub.isFavorite('ui.accent')).toBe(true)
    hub.onlyFavorites.value = true
    expect(hub.filterEntries('').map((e) => e.key)).toEqual(['ui.accent'])
    hub.onlyFavorites.value = false

    // Essentials vs Advanced vs All
    hub.tier.value = 'advanced'
    await Promise.resolve()
    await Promise.resolve()
    expect(hub.filterEntries('').some((e) => e.key === 'cardano.chain_endpoint')).toBe(true)
    expect(hub.filterEntries('').some((e) => e.key === 'ui.accent')).toBe(false)

    // Reset with undo
    await hub.resetWithUndo([
      'ui.accent',
      'ui.density',
      'sync.restored_local_hold',
      'sync.pending_conflicts',
      'automation.review_queue',
      'automation.consumed_keys',
      'privacy.credential_disclosure_history',
      'privacy.credential_stopped_ids',
    ])
    expect(hub.visibleEntries.value.find((e) => e.key === 'ui.accent')!.is_default).toBe(true)
    // Internal holds, pending conflicts, review queues, and disclosure history stay hidden and untouched;
    // stop lists remain protected from bulk Settings resets.
    expect(hub.visibleEntries.value.some((e) => e.key === 'sync.restored_local_hold')).toBe(false)
    expect(hub.visibleEntries.value.some((e) => e.key === 'sync.pending_conflicts')).toBe(false)
    expect(hub.visibleEntries.value.some((e) => e.key === 'automation.review_queue')).toBe(false)
    expect(hub.visibleEntries.value.some((e) => e.key === 'automation.consumed_keys')).toBe(false)
    expect(hub.visibleEntries.value.some((e) => e.key === 'privacy.credential_disclosure_history')).toBe(false)
    expect(store.find((e) => e.key === 'sync.restored_local_hold')!.current_value).toBe('["ui.theme"]')
    expect(store.find((e) => e.key === 'sync.pending_conflicts')!.current_value).toBe('[{"key":"ui.accent"}]')
    expect(store.find((e) => e.key === 'automation.review_queue')!.current_value).toBe('[{"id":"draft-1"}]')
    expect(store.find((e) => e.key === 'automation.consumed_keys')!.current_value).toBe('["slot-1"]')
    expect(store.find((e) => e.key === 'privacy.credential_disclosure_history')!.current_value).toBe('[{"id":"disc-1"}]')
    expect(store.find((e) => e.key === 'privacy.credential_stopped_ids')!.current_value).toBe('["cred-1"]')
    await hub.undoLastReset()
    expect(hub.visibleEntries.value.find((e) => e.key === 'ui.accent')!.current_value).toBe('emerald')
    expect(hub.visibleEntries.value.find((e) => e.key === 'ui.density')!.current_value).toBe('compact')
  })
})

describe('Areas 02 & 03: Role-aware Mobile & Desktop Navigation invariants', () => {
  it('enforces role defaults, 3-5 mobile tabs with More always last, optional Home, and permissions', async () => {
    const {
      defaultMobileTabsForRole,
      normalizeMobileTabs,
      isLandingPermitted,
    } = await import('../useNavigationLayout')

    expect(defaultMobileTabsForRole('learner', false)).toEqual(['home', 'learn', 'goals', 'live', 'more'])
    expect(defaultMobileTabsForRole('instructor', true)).toEqual(['instructor-dashboard', 'instructor-courses', 'instructor-inbox', 'more'])
    expect(defaultMobileTabsForRole('guardian', false)).toEqual(['guardian-family', 'guardian-children', 'guardian-progress', 'guardian-alerts', 'more'])

    // Home is optional; More is always forced last even if placed first or omitted.
    const withoutHome = normalizeMobileTabs(['more', 'goals', 'classrooms', 'discussions'], 'learner', false)
    expect(withoutHome).toEqual(['goals', 'classrooms', 'discussions', 'more'])
    expect(withoutHome.includes('home')).toBe(false)

    // Min 3 tabs (backfills from defaults) & max 5 tabs.
    const tooFew = normalizeMobileTabs(['goals'], 'learner', false)
    expect(tooFew.length).toBe(3)
    expect(tooFew[tooFew.length - 1]).toBe('more')

    const tooMany = normalizeMobileTabs(['home', 'goals', 'classrooms', 'tutoring', 'discussions', 'community'], 'learner', false)
    expect(tooMany.length).toBe(5)
    expect(tooMany[4]).toBe('more')

    // Permissions: learner cannot add instructor or guardian destinations.
    const stripped = normalizeMobileTabs(['instructor-dashboard', 'guardian-children', 'goals', 'tutoring'], 'learner', false)
    expect(stripped).toEqual(['goals', 'tutoring', 'more'])
    expect(isLandingPermitted('/instructor', 'learner', false)).toBe(false)
    expect(isLandingPermitted('/instructor', 'instructor', true)).toBe(true)
  })

  it('keeps sidebar order, visibility, sections and legacy pins across role edits and reload', async () => {
    mocks.isInstructor.value = true
    const { useSettings, clearSettingsCache } = await import('../useSettings')
    const { useNavigationLayout } = await import('../useNavigationLayout')
    const pins = store.find(e => e.key === 'nav.topbar_pinned')!
    pins.current_value = '["goals"]'
    pins.is_default = false
    await useSettings().initialize()
    const nav = useNavigationLayout()
    await nav.resetTopBarPinnedForRole('instructor')
    expect(nav.topBarPinnedIds.value).toEqual(['goals'])
    await nav.saveTopBarPinnedForRole('instructor', ['instructor-inbox'])
    await nav.saveDesktopLayoutForRole('learner', {
      order: ['goals', 'discussions', 'community', 'home', 'skills'],
      hidden: ['community'],
      sections: ['skill_graph', 'classrooms', 'tutoring'],
      hiddenSections: ['classrooms'],
    })
    await nav.saveDesktopLayoutForRole('instructor', {
      ...nav.getDesktopLayoutForRole('instructor'), hidden: ['community'],
    })
    clearSettingsCache()
    await expect(nav.saveDesktopLayoutForRole('learner', nav.desktopLayout.value)).rejects.toThrow('nav.desktop_layout')
    await useSettings().initialize()
    const reloaded = useNavigationLayout()
    expect(reloaded.topBarPinnedIds.value).toEqual(['goals'])
    expect(reloaded.getTopBarPinnedForRole('instructor')).toEqual(['instructor-inbox'])
    expect(reloaded.desktopLayout.value.sections).toEqual(['skill_graph', 'classrooms', 'tutoring'])
    expect(reloaded.desktopLayout.value.hiddenSections).toEqual(['classrooms'])
    expect(reloaded.desktopPrimaryNav.value.map(d => d.id)).toEqual(['goals', 'discussions', 'home', 'skills', 'opportunities'])
    expect(reloaded.getDesktopLayoutForRole('instructor').hidden).toEqual(['community'])
  })

  it('persists independent device-local mobile and desktop layouts and keeps More populated', async () => {
    const { useSettings } = await import('../useSettings')
    const { useNavigationLayout } = await import('../useNavigationLayout')
    await useSettings().initialize()

    const nav = useNavigationLayout()
    // The raised Ask tab takes a place by default, so Goals waits in More.
    expect(nav.mobileTabIds.value).toEqual(['home', 'learn', 'live', 'more'])
    // What the Learn and Live tabs hold is not repeated in More.
    for (const held of ['courses', 'classrooms', 'tutoring']) {
      expect(nav.moreDestinations.value.map((d) => d.id)).not.toContain(held)
    }
    expect(nav.moreDestinations.value.map((d) => d.id)).toContain('goals')
    // Discussions and Community are in More by default.
    expect(nav.moreDestinations.value.map((d) => d.id)).toContain('discussions')
    expect(nav.moreDestinations.value.map((d) => d.id)).toContain('community')

    // Customize mobile without affecting desktop sidebar order.
    await nav.saveMobileTabsForRole('learner', ['goals', 'discussions', 'community', 'more'])
    expect(nav.mobileTabIds.value).toEqual(['goals', 'discussions', 'community', 'more'])
    // Without the hubs pinned, everything they hold is back in More.
    expect(nav.moreDestinations.value.map((d) => d.id)).toEqual(expect.arrayContaining(['learn', 'live', 'courses', 'classrooms', 'tutoring']))
    expect(nav.moreDestinations.value.map((d) => d.id)).toContain('home')
    expect(nav.desktopPrimaryNav.value.map((d) => d.id)).toEqual(['home', 'goals', 'discussions', 'opportunities', 'skills', 'community'])

    // Pin desktop top bar shortcuts and hide a sidebar item.
    await nav.saveTopBarPinned(['goals', 'tutoring'])
    expect(nav.topBarPinnedIds.value).toEqual(['goals', 'tutoring'])
    await nav.saveDesktopLayoutForRole('learner', {
      ...nav.desktopLayout.value,
      hidden: ['community'],
    })
    expect(nav.desktopHiddenNav.value.map((d) => d.id)).toEqual(['community'])
    expect(nav.desktopPrimaryNav.value.map((d) => d.id)).not.toContain('community')
  })

  it('orders the learner sidebar Home, Goals, Discussions, Opportunities, Skills, Community until a saved layout says otherwise', async () => {
    const { useSettings } = await import('../useSettings')
    const { useNavigationLayout, defaultDesktopSidebarOrderForRole } = await import('../useNavigationLayout')
    await useSettings().initialize()
    const nav = useNavigationLayout()
    const learnerDefault = ['home', 'goals', 'discussions', 'opportunities', 'skills', 'community']
    expect(nav.desktopPrimaryNav.value.map(d => d.id)).toEqual(learnerDefault)
    // Other roles keep their own defaults.
    expect(defaultDesktopSidebarOrderForRole('guardian', false)).toEqual(['guardian-children', 'home', 'discussions', 'community', 'skills', 'goals'])
    expect(defaultDesktopSidebarOrderForRole('instructor', false)).toEqual(['instructor-courses', 'instructor-inbox', 'instructor-team'])

    // A saved order wins; items it leaves out follow in default order.
    await nav.saveDesktopLayoutForRole('learner', { ...nav.desktopLayout.value, order: ['community', 'skills', 'home', 'discussions'] })
    expect(nav.desktopPrimaryNav.value.map(d => d.id)).toEqual(['community', 'skills', 'home', 'discussions', 'goals', 'opportunities'])
    await nav.resetDesktopLayoutForRole('learner')
    expect(nav.desktopPrimaryNav.value.map(d => d.id)).toEqual(learnerDefault)
  })
})

describe('Area 04: Appearance & Accessibility', () => {
  it('applies accent, density, font scale, high contrast, and resets cleanly', async () => {
    const { useSettings } = await import('../useSettings')
    const { useAppearance } = await import('../useAppearance')
    await useSettings().initialize()

    const app = useAppearance()
    app.accent.value = 'emerald'
    app.density.value = 'compact'
    app.darkDepth.value = 'black'
    app.fontScale.value = 'lg'
    app.highContrast.value = true
    app.reduceTransparency.value = true
    await Promise.resolve()
    await Promise.resolve()

    expect(document.documentElement.dataset.accent).toBe('emerald')
    expect(document.documentElement.dataset.density).toBe('compact')
    expect(document.documentElement.dataset.depth).toBe('black')
    expect(document.documentElement.dataset.fontScale).toBe('lg')
    expect(document.documentElement.dataset.contrast).toBe('high')
    expect(document.documentElement.dataset.reduceTransparency).toBe('true')

    await app.resetAppearance()
    await Promise.resolve()
    expect(document.documentElement.dataset.accent).toBeUndefined()
    expect(document.documentElement.dataset.contrast).toBeUndefined()
    expect(document.documentElement.dataset.depth).toBeUndefined()
  })
})

describe('Area 05: Home Dashboard Widgets', () => {
  it('reorders, hides, and resets widgets for the current platform', async () => {
    const { useSettings } = await import('../useSettings')
    const { useWidgetConfig, useDashboardWidgetPreferences } = await import('../useWidgetConfig')
    await useSettings().initialize()

    const editor = useWidgetConfig()
    const prefs = useDashboardWidgetPreferences()
    expect(prefs.isWidgetEnabled('continue_learning')).toBe(true)

    const nextMap = {
      ...editor.configMap.value,
      continue_learning: { ...editor.configMap.value.continue_learning, enabled: false },
      skill_progress: { ...editor.configMap.value.skill_progress, order: 0 },
    }
    await editor.saveConfig(nextMap)

    expect(prefs.isWidgetEnabled('continue_learning')).toBe(false)

    await editor.resetAll()
    expect(prefs.isWidgetEnabled('continue_learning')).toBe(true)
  })

  it('uses legacy preferences until a platform saves its own values, and refreshes them on a sync event', async () => {
    const { useSettings } = await import('../useSettings')
    const { useWidgetConfig } = await import('../useWidgetConfig')
    const { useHomeCardLayout } = await import('../useDisplayChoices')
    const { useNavigationLayout } = await import('../useNavigationLayout')
    store.find(entry => entry.key === 'dashboard.widget_config')!.current_value =
      '{"continue_learning":{"enabled":false}}'
    store.find(entry => entry.key === 'nav.landing_page')!.current_value = '/goals'
    await useSettings().initialize()
    const desktop = useWidgetConfig()
    const desktopNav = useNavigationLayout()
    const desktopCards = useHomeCardLayout()
    mocks.platform = 'mobile'
    const mobile = useWidgetConfig()
    const mobileNav = useNavigationLayout()
    const mobileCards = useHomeCardLayout()

    expect(desktop.isWidgetEnabled('continue_learning')).toBe(false)
    expect(mobile.isWidgetEnabled('continue_learning')).toBe(false)
    expect(mobileNav.landingPage.value).toBe('/goals')
    mobileCards.value = 'stacked'
    await mobile.resetAll()
    await mobileNav.saveLandingPage('/home')
    expect(mobile.isWidgetEnabled('continue_learning')).toBe(true)

    mocks.platform = 'desktop'
    expect(desktop.isWidgetEnabled('continue_learning')).toBe(false)
    expect(desktopNav.landingPage.value).toBe('/goals')
    expect(desktopCards.value).toBe('row')
    expect(mobileCards.value).toBe('stacked')

    const remote = store.find(entry => entry.key === 'dashboard.widget_config_desktop')!
    remote.current_value = '{"continue_learning":{"enabled":true}}'
    remote.is_default = false
    await mocks.listen.mock.calls[0]![1]()
    expect(desktop.isWidgetEnabled('continue_learning')).toBe(true)
  })

})

describe('Area 06: Named Private Workspaces', () => {
  it('creates, switches, filters underlying data without mutating it, and deletes back to All Learning', async () => {
    const { useSettings } = await import('../useSettings')
    const { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } = await import('../useWorkspaces')
    await useSettings().initialize()

    const ws = useWorkspaces()
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
    expect(ws.includesCourse('course-1')).toBe(true)

    const created = await ws.createWorkspace({
      name: 'Exam Prep',
      course_ids: ['course-1'],
      goal_ids: ['goal-1'],
    })
    expect(created).not.toBeNull()
    await ws.switchWorkspace(created!.id)
    expect(ws.activeWorkspaceId.value).toBe(created!.id)
    expect(ws.includesCourse('course-1')).toBe(true)
    expect(ws.includesCourse('course-2')).toBe(false)
    expect(ws.includesGoal('goal-1')).toBe(true)
    expect(ws.includesGoal('goal-2')).toBe(false)

    // Deleting active workspace returns to immutable All Learning.
    await ws.deleteWorkspace(created!.id)
    expect(ws.activeWorkspaceId.value).toBe(ALL_LEARNING_WORKSPACE_ID)
    expect(ws.includesCourse('course-2')).toBe(true)
  })
})
