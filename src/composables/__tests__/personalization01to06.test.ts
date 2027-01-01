import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import type { SettingEntry } from '../useSettings'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, callback: () => Promise<void>) => Promise<() => void>>(),
  isInstructor: { value: false },
  isParent: { value: false },
  openings: { value: true },
  platform: 'desktop' as 'desktop' | 'mobile',
}))

vi.mock('../usePlatform', () => ({ customizationPlatform: () => mocks.platform }))
vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('../useAccountStatus', () => ({
  useAccountStatus: () => ({
    isInstructor: ref(mocks.isInstructor.value),
    isParent: ref(mocks.isParent.value),
    openingsAvailable: mocks.openings,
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
    makeEntry({ key: 'nav.topbar_pinned', kind: 'json', category: 'Navigation', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'nav.start_pages_desktop', kind: 'json', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'nav.start_pages_mobile', kind: 'json', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'workspace.added', scope: 'device', kind: 'json', default_value: '[]', current_value: '[]' }),
    makeEntry({ key: 'workspace.current', scope: 'device', default_value: 'learn', current_value: 'learn' }),
    makeEntry({ key: 'workspace.offers_declined', scope: 'device', kind: 'json', default_value: '[]', current_value: '[]' }),
    makeEntry({ key: 'workspace.accents', kind: 'json', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'ui.home_card_layout', default_value: 'row', current_value: 'row' }),
    makeEntry({ key: 'ui.home_card_layout_desktop', default_value: 'row', current_value: 'row' }),
    makeEntry({ key: 'ui.home_card_layout_mobile', default_value: 'row', current_value: 'row' }),
    makeEntry({ key: 'dashboard.widget_config_desktop', kind: 'json', default_value: '{}', current_value: '{}' }),
    makeEntry({ key: 'dashboard.widget_config_mobile', kind: 'json', default_value: '{}', current_value: '{}' }),
    makeEntry({
      key: 'dashboard.widget_config',
      kind: 'json',
      category: 'Dashboard',
      default_value: '{}',
      current_value: '{}',
    }),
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
  mocks.isInstructor.value = false
  mocks.isParent.value = false
  mocks.openings.value = true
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

describe('Areas 02 & 03: each workspace keeps its own phone tabs and desktop menu', () => {
  it('holds 3-5 phone tabs with More last, and Learn first outside Learn', async () => {
    const { defaultMobileTabs, normalizeMobileTabs, isStartPage } = await import('../useNavigationLayout')

    expect(defaultMobileTabs('learn')).toEqual(['home', 'learn', 'goals', 'live', 'more'])
    expect(defaultMobileTabs('teach')).toEqual(['ws:learn', 'instructor-dashboard', 'instructor-courses', 'instructor-inbox', 'more'])
    expect(defaultMobileTabs('family')).toEqual(['ws:learn', 'guardian-children', 'guardian-family', 'guardian-alerts', 'more'])
    expect(defaultMobileTabs('hiring')).toEqual(['ws:learn', 'interviews', 'more'])
    // The first workspace added takes Live's place, with and without Ask.
    expect(defaultMobileTabs('learn', { extras: ['family', 'teach'] })).toEqual(['home', 'learn', 'goals', 'ws:family', 'more'])
    expect(defaultMobileTabs('learn', { extras: ['teach'], askTab: true })).toEqual(['home', 'learn', 'ws:teach', 'more'])

    // Home is optional; More is always forced last even if placed first or omitted.
    expect(normalizeMobileTabs(['more', 'goals', 'classrooms', 'discussions'], 'learn')).toEqual(['goals', 'classrooms', 'discussions', 'more'])
    // A bar somebody chose stays as it is when a workspace is added.
    const own = ['home', 'goals', 'live', 'more'] as const
    expect(normalizeMobileTabs(own, 'learn', { extras: ['teach'] })).toEqual(own)
    // Learn leads the other bars wherever it was put.
    expect(normalizeMobileTabs(['instructor-inbox', 'ws:learn', 'instructor-team'], 'teach')).toEqual(['ws:learn', 'instructor-inbox', 'instructor-team', 'more'])

    // At least three tabs (filled from the defaults) and at most five.
    const tooFew = normalizeMobileTabs(['goals'], 'learn')
    expect(tooFew).toEqual(['goals', 'home', 'more'])
    const tooMany = normalizeMobileTabs(['home', 'goals', 'classrooms', 'tutoring', 'discussions', 'community'], 'learn')
    expect(tooMany).toHaveLength(5)
    expect(tooMany[4]).toBe('more')
    expect(normalizeMobileTabs(tooMany, 'learn', { askTab: true })).toHaveLength(4)

    // Only what belongs here: not another workspace's screens, nor one this device lacks.
    expect(normalizeMobileTabs(['instructor-dashboard', 'guardian-children', 'ws:family', 'goals', 'tutoring'], 'learn')).toEqual(['goals', 'tutoring', 'more'])
    expect(isStartPage('/instructor', 'learn')).toBe(false)
    expect(isStartPage('/instructor', 'teach')).toBe(true)
  })

  it('keeps each workspace\'s menu and pins across edits and reload', async () => {
    store.find(e => e.key === 'workspace.added')!.current_value = '["teach"]'
    const { useSettings, clearSettingsCache } = await import('../useSettings')
    const { useNavigationLayout } = await import('../useNavigationLayout')
    await useSettings().initialize()
    const nav = useNavigationLayout()
    await nav.saveTopBarPinned('learn', ['goals'])
    await nav.saveTopBarPinned('teach', ['instructor-inbox'])
    await nav.saveDesktopLayout('learn', { order: ['goals', 'discussions', 'community', 'home', 'skills'], hidden: ['skills'], hideGraph: true })
    await nav.saveDesktopLayout('teach', { ...nav.getDesktopLayout('teach'), hidden: ['instructor-ai'] })
    clearSettingsCache()
    await expect(nav.saveDesktopLayout('learn', nav.desktopLayout.value)).rejects.toThrow('nav.desktop_layout')
    await useSettings().initialize()
    const reloaded = useNavigationLayout()
    expect(reloaded.topBarPinned.value.map(d => d.id)).toEqual(['goals'])
    expect(reloaded.getTopBarPinned('teach')).toEqual(['instructor-inbox'])
    expect(reloaded.desktopLayout.value.hideGraph).toBe(true)
    // The saved order wins; the rest of the menu follows in its own order.
    expect(reloaded.menuFor('learn').map(d => d.id)).toEqual(['goals', 'discussions', 'community', 'home', 'learn', 'live', 'credentials'])
    expect(reloaded.menuFor('teach').map(d => d.id)).toEqual(['instructor-dashboard', 'instructor-courses', 'instructor-inbox', 'classrooms', 'tutoring', 'instructor-team', 'instructor-workflows'])
  })

  it('has no Opportunities in any menu, tab or pin when the profile has none', async () => {
    const { useSettings } = await import('../useSettings')
    const { normalizeMobileTabs, useNavigationLayout } = await import('../useNavigationLayout')
    await useSettings().initialize()
    const tabs = ['home', 'opportunities', 'goals'] as const
    expect(useNavigationLayout().moreDestinations.value.map(d => d.id)).toContain('opportunities')
    expect(useNavigationLayout().getDesktopLayout('learn').order).toContain('opportunities')
    expect(normalizeMobileTabs(tabs, 'learn')).toContain('opportunities')
    mocks.openings.value = false
    expect(useNavigationLayout().moreDestinations.value.map(d => d.id)).not.toContain('opportunities')
    expect(useNavigationLayout().getDesktopLayout('learn').order).not.toContain('opportunities')
    expect(normalizeMobileTabs(tabs, 'learn')).not.toContain('opportunities')
  })

  it('changes the phone bar without the desktop menu, and More holds the rest', async () => {
    const { useSettings } = await import('../useSettings')
    const { useNavigationLayout } = await import('../useNavigationLayout')
    await useSettings().initialize()

    const nav = useNavigationLayout()
    const more = () => nav.moreDestinations.value.map((d) => d.id)
    // The raised Ask tab takes a place by default, so Goals waits in More.
    expect(nav.mobileTabIds.value).toEqual(['home', 'learn', 'live', 'more'])
    expect(more()).toEqual(expect.arrayContaining(['goals', 'discussions', 'community', 'opportunities']))
    // What the Live tab holds is not repeated in More.
    expect(more()).not.toContain('classrooms')
    expect(more()).not.toContain('tutoring')

    await nav.saveMobileTabs('learn', ['goals', 'discussions', 'community', 'more'])
    expect(nav.mobileTabIds.value).toEqual(['goals', 'discussions', 'community', 'more'])
    expect(more()).toEqual(expect.arrayContaining(['home', 'learn', 'live', 'classrooms', 'tutoring']))
    const menu = ['home', 'learn', 'live', 'goals', 'skills', 'discussions', 'credentials']
    expect(nav.menuFor('learn').map((d) => d.id)).toEqual(menu)

    await nav.saveDesktopLayout('learn', { ...nav.desktopLayout.value, hidden: [...nav.desktopLayout.value.hidden, 'discussions'] })
    expect(nav.hasHiddenMenu.value).toBe(true)
    expect(nav.menuFor('learn').map((d) => d.id)).not.toContain('discussions')
    await nav.saveDesktopLayout('learn')
    expect(nav.menuFor('learn').map((d) => d.id)).toEqual(menu)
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

  it('gives each workspace its own colour', async () => {
    const { useSettings } = await import('../useSettings')
    const { accentFor, setAccentFor } = await import('../useAppearance')
    await useSettings().initialize()
    expect([accentFor('learn'), accentFor('teach')]).toEqual(['indigo', 'amber'])
    await setAccentFor('teach', 'rose')
    expect([accentFor('learn'), accentFor('teach'), accentFor('hiring')]).toEqual(['indigo', 'rose', 'sky'])
    await setAccentFor('learn', 'emerald')
    await setAccentFor('teach', null)
    expect([accentFor('learn'), accentFor('teach')]).toEqual(['emerald', 'amber'])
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
    store.find(entry => entry.key === 'nav.start_pages_desktop')!.current_value = '{"learn":"/goals"}'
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
    expect(mobileNav.startPath('learn')).toBe('/home')
    mobileCards.value = 'stacked'
    await mobile.resetAll()
    await mobileNav.saveStartPage('learn', '/skills')
    expect(mobile.isWidgetEnabled('continue_learning')).toBe(true)

    mocks.platform = 'desktop'
    expect(desktop.isWidgetEnabled('continue_learning')).toBe(false)
    expect(mobileNav.startPath('learn')).toBe('/skills')
    expect(desktopNav.startPath('learn')).toBe('/goals')
    expect(desktopCards.value).toBe('row')
    expect(mobileCards.value).toBe('stacked')

    const remote = store.find(entry => entry.key === 'dashboard.widget_config_desktop')!
    remote.current_value = '{"continue_learning":{"enabled":true}}'
    remote.is_default = false
    await mocks.listen.mock.calls[0]![1]()
    expect(desktop.isWidgetEnabled('continue_learning')).toBe(true)
  })

})
