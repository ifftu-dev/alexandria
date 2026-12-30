import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import commonLocale from '@/locales/en/common.json'
import dashboardLocale from '@/locales/en/dashboard.json'
import guardianLocale from '@/locales/en/guardian.json'
import networkLocale from '@/locales/en/network.json'
import settingsLocale from '@/locales/en/settings.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, cb: () => Promise<void>) => Promise<() => void>>(),
  push: vi.fn(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@/composables/useSkillBloom', () => ({
  useSkillBloom: () => ({ earned: () => null, aim: () => null, known: () => false, name: () => '' }),
}))
vi.mock('vue-router', () => ({
  onBeforeRouteLeave: vi.fn(),
  RouterLink: { props: ['to'], template: '<a><slot /></a>' },
  useRouter: () => ({ push: mocks.push }),
}))
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({
    activeProfileId: ref<string | null>('profile-1'),
    isLockBlocked: ref(false),
  }),
  onProfileLocked: vi.fn(() => () => {}),
  onProfileReady: vi.fn(() => () => {}),
}))
vi.mock('@/composables/useAuth', () => ({
  useAuth: () => ({ displayName: ref('Ada Lovelace') }),
}))
vi.mock('@/composables/useP2P', () => ({
  useP2P: () => ({
    status: ref({ is_running: true }),
    start: vi.fn(async () => {}),
    startPolling: vi.fn(),
  }),
}))
vi.mock('@/composables/useContentSync', () => ({
  useContentSync: () => ({
    startContentSync: vi.fn(),
    completeContentSync: vi.fn(),
    failContentSync: vi.fn(),
  }),
}))
vi.mock('@/composables/usePlatform', () => ({
  currentPlatform: 'macos',
  customizationPlatform: () => 'desktop',
  usePlatform: () => ({ isMobilePlatform: ref(false) }),
}))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({ isInstructor: ref(false), status: ref(null), isParent: ref(false), staffCourses: ref([]) }),
}))

function makeEntry(overrides: Partial<SettingEntry> & { key: string }): SettingEntry {
  return {
    scope: 'sync',
    category: 'Workspaces',
    label: overrides.key,
    description: '',
    kind: 'string',
    default_value: '',
    current_value: '',
    is_default: true,
    ...overrides,
  }
}

let store: SettingEntry[] = []

function buildI18n() {
  return createI18n({
    legacy: false,
    locale: 'en',
    messages: {
      en: {
        common: commonLocale,
        dashboard: dashboardLocale,
        guardian: guardianLocale,
        network: networkLocale,
        settings: settingsLocale,
      },
    },
  })
}

beforeEach(() => {
  vi.resetModules()
  mocks.push.mockReset()
  mocks.listen.mockReset().mockResolvedValue(() => {})

  const workspaces = [
    {
      id: 'ws-focus-1',
      name: 'Enrolled Only',
      description: '',
      color: 'indigo',
      course_ids: ['course-1'],
      goal_ids: ['goal-1'],
      classroom_ids: [],
      created_at: '2026-01-01T00:00:00Z',
    },
    {
      id: 'ws-empty-1',
      name: 'Blank Slate',
      description: '',
      color: 'rose',
      course_ids: [],
      goal_ids: [],
      classroom_ids: [],
      created_at: '2026-01-01T00:00:00Z',
    },
  ]

  store = [
    makeEntry({
      key: 'workspaces.list',
      kind: 'json',
      default_value: '[]',
      current_value: JSON.stringify(workspaces),
      is_default: false,
    }),
    makeEntry({
      key: 'workspaces.active_id',
      scope: 'device',
      default_value: 'all',
      current_value: 'all',
      is_default: true,
    }),
    makeEntry({
      key: 'dashboard.widget_config',
      kind: 'json',
      category: 'Dashboard',
      default_value: '{}',
      current_value: '{}',
    }),
    makeEntry({
      key: 'learner.targets',
      kind: 'json',
      category: 'Learner',
      default_value: '[]',
      current_value: JSON.stringify([
        { id: 'goal-1', label: 'Math Mastery', goal_skill_ids: ['s-1'], created_at: '2026-01-01T00:00:00Z' },
        { id: 'goal-2', label: 'Art History', goal_skill_ids: ['s-2'], created_at: '2026-01-01T00:00:00Z' },
      ]),
      is_default: false,
    }),
  ]

  mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
    if (cmd === 'list_settings') return store.map((e) => ({ ...e }))
    if (cmd === 'set_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = String(args.value)
        target.is_default = target.current_value === target.default_value
      }
      return null
    }
    if (cmd === 'hydrate_catalog_courses') return 0
    if (cmd === 'list_courses') {
      return [
        { id: 'course-1', title: 'Calculus I', kind: 'course' },
        { id: 'course-2', title: 'World History', kind: 'course' },
        { id: 'tut-1', title: 'Quick Git', kind: 'tutorial' },
      ]
    }
    if (cmd === 'list_enrollments') {
      return [
        { id: 'enr-1', course_id: 'course-1', status: 'active', enrolled_at: '2026-01-01T00:00:00Z' },
      ]
    }
    if (cmd === 'list_course_timings') return []
    if (cmd === 'get_reputation') return []
    if (cmd === 'get_my_skill_graph') return null
    if (cmd === 'get_local_did') return null
    if (cmd === 'check_my_username_conflict') return null
    if (cmd === 'compute_learning_path') return { earned_count: 0, total: 1, steps: [] }
    return null
  })
})

/** Switching lives in the app's top bar, outside this page. */
async function switchWorkspace(id: string) {
  const { useWorkspaces } = await import('@/composables/useWorkspaces')
  await useWorkspaces().switchWorkspace(id)
}

describe('Home workspace filtering', () => {
  it.each([true, false])('only development builds offer samples, even where Settings has the picker (%s)', async (tools) => {
    const original = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (cmd, args) => {
      if (cmd === 'list_courses' || cmd === 'list_enrollments') return []
      if (cmd === 'developer_access') return { test_data: true, tools }
      if (cmd === 'dev_seed_catalog') return { enabled: true, resources: [{ category: 'Courses', installed: false }] }
      if (cmd === 'list_settings') {
        const entries = await original(cmd, args) as SettingEntry[]
        return entries.filter(entry => entry.key !== 'learner.targets')
      }
      return original(cmd, args)
    })
    const { default: Home } = await import('./Home.vue')
    const wrapper = mount(Home, { global: { plugins: [buildI18n()], stubs: {
      RouterLink: true, HomeInterviewCard: true, InfoTip: true, DeveloperSeedsPanel: true,
    } } })
    await flushPromises()
    expect(wrapper.find('[data-testid="home-add-samples"]').exists()).toBe(tools)
    expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'dev_seed_run')).toBe(false)
    wrapper.unmount()
  })

  it('shows zero credential confidence when the profile has active evidence', async () => {
    const original = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (cmd, args) => {
      if (cmd === 'get_local_did') return 'did:fixture:learner'
      if (cmd === 'list_derived_states') return [{ confidence: 0, active_evidence_count: 1 }]
      return original(cmd, args)
    })
    const { default: Home } = await import('./Home.vue')
    const wrapper = mount(Home, { global: { plugins: [buildI18n()], stubs: {
      RouterLink: true, HomeInterviewCard: true, HomeLearningCard: true, InfoTip: true, DeveloperSeedsPanel: true,
    } } })
    await flushPromises()
    expect(wrapper.get('[data-testid="home-confidence"]').text()).toBe('0%')
    expect(wrapper.get('[data-testid="home-widget-skill_progress"]').text())
      .toContain('How strongly your credentials support the skills you’ve shown.')
    wrapper.unmount()
  })

  it('never falls back to unfiltered courses when a workspace filters out courses, and restores all on All Learning', async () => {
    const { default: Home } = await import('./Home.vue')
    const wrapper = mount(Home, {
      global: {
        plugins: [buildI18n()],
        stubs: {
          RouterLink: { template: '<a v-bind="$attrs"><slot /></a>' },
          HomeLearningCard: { props: ['course'], template: '<div data-testid="course-card">{{ course.title }}</div>' },
          HomeInterviewCard: true,
          WidgetConfigPanel: true,
          LearningPathView: true,
          InfoTip: true,
          StatusBadge: true,
        },
      },
    })
    await flushPromises()
    const titlesIn = (list: string) =>
      wrapper.findAll(`[data-testid="${list}"] [data-testid="course-card"]`).map((c) => c.text())
    const courseTitles = () => titlesIn('home-courses-list')
    const tutorialTitles = () => titlesIn('home-tutorials-list')

    // In All Learning, Courses lists the started course first, then the rest;
    // Tutorials lists Quick Git.
    expect(courseTitles()).toEqual(['Calculus I', 'World History'])
    expect(tutorialTitles()).toEqual(['Quick Git'])

    // Switch to Blank Slate workspace (0 courses, 0 goals): must NOT leak World History!
    await switchWorkspace('ws-empty-1')
    await flushPromises()

    expect(wrapper.findAll('[data-testid="course-card"]')).toHaveLength(0)
    expect(wrapper.find('[data-testid="home-widget-recommended"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="home-courses-workspace-empty"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="home-goals-workspace-empty"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="home-widget-tutorials"]').exists()).toBe(false)

    // Clicking Show All Learning restores everything.
    await wrapper.get('[data-testid="home-courses-show-all"]').trigger('click')
    await flushPromises()

    expect(courseTitles()).toEqual(['Calculus I', 'World History'])
    expect(tutorialTitles()).toEqual(['Quick Git'])
    expect(wrapper.find('[data-testid="home-goals-workspace-empty"]').exists()).toBe(false)
  })
})

describe('Home goal switching and focus', () => {
  const stubs = {
    RouterLink: { template: '<a v-bind="$attrs"><slot /></a>' },
    HomeLearningCard: { props: ['course'], template: '<div data-testid="course-card">{{ course.title }}</div>' },
    HomeInterviewCard: true, LearningPathView: true, InfoTip: true, DeveloperSeedsPanel: true,
  }
  const started = { status: 'active', enrolled_at: '2026-01-01T00:00:00Z', last_element_id: 'lesson', last_activity_at: '2026-01-02T00:00:00Z' }

  /** Calculus teaches goal 1's skill; Art history is on goal 2's path but not started. */
  function backend(overrides: Record<string, unknown> = {}) {
    const original = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (cmd, args) => {
      if (cmd in overrides) return overrides[cmd]
      if (cmd === 'list_courses') {
        return [
          { id: 'course-1', title: 'Calculus I', kind: 'course', skill_ids: ['s-1'] },
          { id: 'course-2', title: 'World History', kind: 'course', skill_ids: ['s-9'] },
          { id: 'course-3', title: 'Colour theory', kind: 'course', skill_ids: null },
        ]
      }
      if (cmd === 'list_enrollments') {
        return [
          { id: 'enr-2', course_id: 'course-2', ...started },
          { id: 'enr-1', course_id: 'course-1', ...started },
        ]
      }
      if (cmd === 'compute_learning_path') {
        const art = (args?.goalSkillIds as string[])[0] === 's-2'
        return { earned_count: 0, total: 1, steps: [{
          skill_id: art ? 's-2' : 's-1', name: art ? 'Colour' : 'Limits', status: 'available',
          course_recs: art ? [{ id: 'course-3', title: 'Colour theory' }] : [],
        }] }
      }
      return original(cmd, args)
    })
  }

  async function mountHome() {
    const { default: Home } = await import('./Home.vue')
    const wrapper = mount(Home, { attachTo: document.body, global: { plugins: [buildI18n()], stubs } })
    await flushPromises()
    return wrapper
  }
  type Wrapper = Awaited<ReturnType<typeof mountHome>>
  const hero = (wrapper: Wrapper) => wrapper.get('[data-testid="home-widget-hero"]')
  const choose = (wrapper: Wrapper, id: string) => wrapper.get(`[data-testid="home-goal-${id}"]`).trigger('click')

  it('narrows Continue learning to the chosen goal and back, leaving the other sections alone', async () => {
    backend()
    const wrapper = await mountHome()
    expect(hero(wrapper).text()).toContain('World History')

    await choose(wrapper, 'goal-1')
    expect(hero(wrapper).text()).toContain('Calculus I')
    expect(hero(wrapper).text()).not.toContain('World History')
    expect(wrapper.get('[data-testid="home-goal-next"]').text()).toContain('Next: Limits')
    expect(wrapper.get('[data-testid="home-goal-goal-1"]').attributes('aria-pressed')).toBe('true')
    expect(wrapper.findAll('[data-testid="home-courses-list"] [data-testid="course-card"]')).toHaveLength(3)

    await choose(wrapper, 'all')
    expect(hero(wrapper).text()).toContain('World History')
    expect(wrapper.find('[data-testid="home-goal-next"]').exists()).toBe(false)
    wrapper.unmount()
  })

  it('offers the course the path recommends when nothing of the goal is started', async () => {
    backend()
    const wrapper = await mountHome()
    await choose(wrapper, 'goal-2')
    expect(hero(wrapper).text()).toContain('Colour theory')
    await hero(wrapper).get('button').trigger('click')
    expect(mocks.push).toHaveBeenLastCalledWith('/courses/course-3')
    wrapper.unmount()
  })

  it('opens the learning path when no local course serves the goal, and claims none', async () => {
    backend({ list_courses: [{ id: 'course-2', title: 'World History', kind: 'course', skill_ids: ['s-9'] }] })
    const wrapper = await mountHome()
    await choose(wrapper, 'goal-2')
    expect(hero(wrapper).text()).toContain('Work towards Colour')
    expect(hero(wrapper).text()).not.toContain('World History')
    await hero(wrapper).get('button').trigger('click')
    await flushPromises()
    expect(document.querySelector('[role="dialog"]')?.textContent).toContain('Art History')
    expect(mocks.push).not.toHaveBeenCalled()
    wrapper.unmount()
  })

  it('focuses Home in place, keeps it over a lesson visit, and saves nothing', async () => {
    backend()
    const first = await mountHome()
    const toggle = () => first.get('[data-testid="home-focus"]')
    expect(toggle().attributes('role')).toBe('switch')
    expect(toggle().attributes('aria-checked')).toBe('false')
    // The carousel is on its second course, and focusing must not reset it.
    await hero(first).get('button[aria-label="Next course"]').trigger('click')
    const shown = () => first.get('[data-testid="home-resume"]').text()
    const before = shown()

    await toggle().trigger('click')
    expect(toggle().attributes('aria-checked')).toBe('true')
    expect(shown()).toBe(before)
    expect(first.find('[data-testid="home-goal-switcher"]').exists()).toBe(true)
    expect(first.find('[data-testid="home-courses-list"]').exists()).toBe(false)
    expect(first.findAll('[data-testid^="home-widget-"]').map(w => w.attributes('data-testid'))
      .filter(id => !['home-widget-hero', 'home-widget-interviews'].includes(id!))).toEqual([])
    expect(mocks.push).not.toHaveBeenCalled()
    first.unmount()

    const second = await mountHome()
    expect(second.get('[data-testid="home-focus"]').attributes('aria-checked')).toBe('true')
    await second.get('[data-testid="home-focus"]').trigger('click')
    expect(second.find('[data-testid="home-courses-list"]').exists()).toBe(true)
    expect(mocks.invoke.mock.calls.some(([cmd]) => cmd === 'set_setting')).toBe(false)
    second.unmount()
  })

  it('keeps what it showed, with a retry, when Home fails to reload', async () => {
    backend()
    const first = await mountHome()
    await first.get('[data-testid="home-focus"]').trigger('click')
    first.unmount()
    const working = mocks.invoke.getMockImplementation()!
    mocks.invoke.mockImplementation(async (cmd, args) => {
      if (cmd === 'list_courses' || cmd === 'list_enrollments') throw new Error('offline')
      return working(cmd, args)
    })
    const failed = await mountHome()
    expect(failed.find('[role="alert"]').exists()).toBe(true)
    expect(hero(failed).text()).toContain('World History')
    expect(failed.get('[data-testid="home-focus"]').attributes('aria-checked')).toBe('true')
    await failed.get('[data-testid="home-focus"]').trigger('click')
    expect(failed.get('[data-testid="home-widget-courses"]').text()).toContain('Calculus I')
    failed.unmount()
  })

  it('keeps the goal across a visit to a lesson', async () => {
    backend()
    const first = await mountHome()
    await choose(first, 'goal-1')
    first.unmount()
    const second = await mountHome()
    expect(second.get('[data-testid="home-goal-goal-1"]').attributes('aria-pressed')).toBe('true')
    expect(hero(second).text()).toContain('Calculus I')
    second.unmount()
  })

  it('shows only the goals of the active workspace and drops one it leaves out', async () => {
    backend()
    const wrapper = await mountHome()
    await choose(wrapper, 'goal-2')
    await switchWorkspace('ws-focus-1')
    await flushPromises()
    expect(wrapper.find('[data-testid="home-goal-goal-2"]').exists()).toBe(false)
    expect(wrapper.get('[data-testid="home-goal-all"]').attributes('aria-pressed')).toBe('true')
    await switchWorkspace('all')
    await flushPromises()
    expect(wrapper.get('[data-testid="home-goal-all"]').attributes('aria-pressed')).toBe('true')
    wrapper.unmount()
  })

  it('offers neither control after a failure, and no goal switcher without goals', async () => {
    store = store.filter(entry => entry.key !== 'learner.targets')
    vi.resetModules()
    const noGoals = await mountHome()
    expect(noGoals.find('[data-testid="home-goal-switcher"]').exists()).toBe(false)
    noGoals.unmount()

    vi.resetModules()
    mocks.invoke.mockImplementation(async (cmd) => {
      if (cmd === 'list_courses' || cmd === 'list_enrollments') throw new Error('offline')
      if (cmd === 'get_reputation' || cmd === 'list_course_timings') return []
      return cmd === 'list_settings' ? store.map(e => ({ ...e })) : null
    })
    const failed = await mountHome()
    expect(failed.find('[role="alert"]').exists()).toBe(true)
    expect(failed.find('[data-testid="home-goal-switcher"]').exists()).toBe(false)
    expect(failed.find('[data-testid="home-focus"]').exists()).toBe(false)
    failed.unmount()
  })

  it('moves between goals with the arrow, Home and End keys', async () => {
    backend()
    const wrapper = await mountHome()
    const focused = () => document.activeElement?.getAttribute('data-testid')
    const press = (key: string) => document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }))
    ;(wrapper.get('[data-testid="home-goal-all"]').element as HTMLElement).focus()
    press('ArrowRight')
    expect(focused()).toBe('home-goal-goal-1')
    press('End')
    expect(document.activeElement?.textContent).toContain('Add a goal')
    press('Home')
    expect(focused()).toBe('home-goal-all')
    expect(wrapper.get('[data-testid="home-goal-all"]').attributes('aria-pressed')).toBe('true')
    wrapper.unmount()
  })
})
