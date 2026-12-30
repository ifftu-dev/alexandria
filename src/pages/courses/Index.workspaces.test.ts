import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { reactive, ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import commonLocale from '@/locales/en/common.json'
import coursesLocale from '@/locales/en/courses.json'
import settingsLocale from '@/locales/en/settings.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, cb: () => Promise<void>) => Promise<() => void>>(),
  push: vi.fn(),
  emptyCatalog: false,
  failListSettings: false,
  failListCourses: false,
  failHydrateCatalog: false,
}))

const mockRoute = reactive<{ query: Record<string, string> }>({ query: {} })
const activeProfileIdRef = ref<string | null>('profile-1')

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('vue-router', () => ({
  useRoute: () => mockRoute,
  useRouter: () => ({ push: mocks.push }),
}))
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({ activeProfileId: activeProfileIdRef }),
  onProfileReady: vi.fn(() => () => {}),
  onProfileLocked: vi.fn(() => () => {}),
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
        courses: coursesLocale,
        settings: settingsLocale,
      },
    },
  })
}

const sampleCourses = [
  { id: 'c-1', title: 'Linear Algebra', kind: 'course', skill_ids: ['skill-math'] },
  { id: 'c-2', title: 'World History', kind: 'course', skill_ids: ['skill-history'] },
  { id: 't-1', title: 'Quick Matrices', kind: 'tutorial', skill_ids: ['skill-math'] },
  { id: 't-2', title: 'Quick Timelines', kind: 'tutorial', skill_ids: ['skill-history'] },
]

function seedStore(activeId = 'all') {
  const workspaces = [
    {
      id: 'ws-math-1',
      name: 'Math Track',
      description: '',
      color: 'indigo',
      course_ids: ['c-1', 't-1'],
      goal_ids: [],
      classroom_ids: [],
      created_at: '2026-01-01T00:00:00Z',
    },
    {
      id: 'ws-empty-1',
      name: 'No Courses',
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
      current_value: activeId,
      is_default: activeId === 'all',
    }),
  ]
}

beforeEach(() => {
  vi.resetModules()
  sessionStorage.clear()
  mockRoute.query = {}
  activeProfileIdRef.value = 'profile-1'
  mocks.emptyCatalog = false
  mocks.failListSettings = false
  mocks.failListCourses = false
  mocks.failHydrateCatalog = false
  mocks.push.mockReset()
  mocks.listen.mockReset().mockResolvedValue(() => {})
  seedStore('all')

  mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
    if (cmd === 'list_settings') {
      if (mocks.failListSettings) throw new Error('settings load failed')
      return store.map((e) => ({ ...e }))
    }
    if (cmd === 'set_setting' && args) {
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = String(args.value)
        target.is_default = target.current_value === target.default_value
      }
      return null
    }
    if (cmd === 'hydrate_catalog_courses') {
      if (mocks.failHydrateCatalog) throw new Error('offline catalog sync failed')
      return 0
    }
    if (cmd === 'list_courses') {
      if (mocks.failListCourses) throw new Error('list_courses failed')
      return mocks.emptyCatalog ? [] : sampleCourses
    }
    if (cmd === 'get_skill' && args) {
      return { skill: { id: args.skillId, name: args.skillId === 'skill-math' ? 'Math' : 'History' } }
    }
    return null
  })
})

function mountCoursesIndex(component: Parameters<typeof mount>[0]) {
  return mount(component, {
    global: {
      plugins: [buildI18n()],
      mocks: {
        $router: { push: mocks.push },
      },
      stubs: {
        CourseCard: { props: ['course'], template: '<div data-testid="course-card">{{ course.title }}</div>' },
        OpenPackageFileButton: true,
      },
    },
  })
}

/** Switching lives in the app's top bar, outside this page. */
async function switchWorkspace(id: string) {
  const { useWorkspaces } = await import('@/composables/useWorkspaces')
  await useWorkspaces().switchWorkspace(id)
}

describe('Courses Index workspace filtering', () => {
  it('offers local package import without instructor-only routes for an empty learner catalog', async () => {
    mocks.emptyCatalog = true
    const { default: CoursesIndex } = await import('./Index.vue')
    const wrapper = mountCoursesIndex(CoursesIndex)
    await flushPromises()
    expect(wrapper.text()).toContain(coursesLocale.index.emptyCoursesTitle)
    expect(wrapper.findAll('open-package-file-button-stub')).toHaveLength(1)
    expect(wrapper.text()).not.toContain(coursesLocale.index.createFirstCourse)
    expect(wrapper.text()).not.toContain(coursesLocale.index.newTutorial)
    expect(wrapper.text()).not.toContain(coursesLocale.index.newCourse)
    wrapper.unmount()
  })

  it('opens the real composer only for instructor accounts in teaching mode', async () => {
    mocks.emptyCatalog = true
    const instructor = ref(true)
    const teaching = ref(true)
    vi.doMock('@/composables/useAccountStatus', () => ({ useAccountStatus: () => ({ isInstructor: instructor }) }))
    vi.doMock('@/composables/useMode', () => ({ useMode: () => ({ isInstructorMode: teaching }) }))
    try {
      const { default: CoursesIndex } = await import('./Index.vue')
      const wrapper = mountCoursesIndex(CoursesIndex)
      await flushPromises()
      const create = () => wrapper.findAll('button').find(button => button.text() === coursesLocale.index.createFirstCourse)
      await create()!.trigger('click')
      expect(mocks.push).toHaveBeenCalledWith('/instructor/composer/new?kind=course')
      teaching.value = false
      await flushPromises()
      expect(create()).toBeUndefined()
      teaching.value = true
      instructor.value = false
      await flushPromises()
      expect(create()).toBeUndefined()
      wrapper.unmount()
    } finally {
      vi.doUnmock('@/composables/useAccountStatus')
      vi.doUnmock('@/composables/useMode')
    }
  })

  it('filters courses by active workspace, composes with kind filter, handles empty workspace, and restores all on All Learning', async () => {
    const { default: CoursesIndex } = await import('./Index.vue')
    const wrapper = mountCoursesIndex(CoursesIndex)
    await flushPromises()

    // In All Learning, all 4 courses/tutorials appear.
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual([
      'Linear Algebra',
      'World History',
      'Quick Matrices',
      'Quick Timelines',
    ])

    // Switch to Math Track workspace (c-1 + t-1).
    await switchWorkspace('ws-math-1')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual([
      'Linear Algebra',
      'Quick Matrices',
    ])

    // Compose with kind filter = tutorial -> only Quick Matrices.
    const kindButtons = wrapper.findAll('button[aria-pressed]')
    await kindButtons[2]!.trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual(['Quick Matrices'])

    // Switch to empty workspace -> dedicated empty state with All Learning button.
    await switchWorkspace('ws-empty-1')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="course-card"]')).toHaveLength(0)
    expect(wrapper.find('[data-testid="courses-workspace-empty"]').exists()).toBe(true)

    // Restore All Learning -> tutorial kind filter still applies and shows both tutorials.
    await wrapper.get('[data-testid="courses-workspace-show-all"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual([
      'Quick Matrices',
      'Quick Timelines',
    ])
  })

  it('hydrates workspace settings on direct skillId navigation and offers Show All Learning when workspace hides matching skill courses', async () => {
    seedStore('ws-math-1')
    mockRoute.query = { skillId: 'skill-history' }

    const { default: CoursesIndex } = await import('./Index.vue')
    const wrapper = mountCoursesIndex(CoursesIndex)
    await flushPromises()

    // Math Track has no history courses, so filtered list is empty even though history courses exist in All Learning.
    expect(wrapper.findAll('[data-testid="course-card"]')).toHaveLength(0)
    expect(wrapper.find('[data-testid="courses-workspace-show-all"]').exists()).toBe(true)

    // Clicking Show All Learning restores the history courses while preserving skillId filter.
    await wrapper.get('[data-testid="courses-workspace-show-all"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual([
      'World History',
      'Quick Timelines',
    ])
  })

  it('shows a retryable error instead of unfiltered All Learning when workspace settings fail to initialize', async () => {
    seedStore('ws-math-1')
    mocks.failListSettings = true

    const { default: CoursesIndex } = await import('./Index.vue')
    const wrapper = mountCoursesIndex(CoursesIndex)
    await flushPromises()

    expect(wrapper.find('[data-testid="courses-load-error"]').exists()).toBe(true)
    expect(wrapper.findAll('[data-testid="course-card"]')).toHaveLength(0)

    // Retrying after settings recover restores the filtered workspace view.
    mocks.failListSettings = false
    await wrapper.get('[data-testid="courses-retry-btn"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="courses-load-error"]').exists()).toBe(false)
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual([
      'Linear Algebra',
      'Quick Matrices',
    ])
  })

  it('shows a retryable error instead of empty state when list_courses fails, while keeping catalog hydration optional', async () => {
    mocks.failHydrateCatalog = true
    mocks.failListCourses = true

    const { default: CoursesIndex } = await import('./Index.vue')
    const wrapper = mountCoursesIndex(CoursesIndex)
    await flushPromises()

    expect(wrapper.find('[data-testid="courses-load-error"]').exists()).toBe(true)
    expect(wrapper.text()).not.toContain(coursesLocale.index.emptyCoursesTitle)

    // Retry with list_courses succeeding while hydrate_catalog_courses still fails.
    mocks.failListCourses = false
    await wrapper.get('[data-testid="courses-retry-btn"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="courses-load-error"]').exists()).toBe(false)
    expect(wrapper.findAll('[data-testid="course-card"]')).toHaveLength(4)
  })

  it('ignores stale profile responses when activeProfileId changes mid-load', async () => {
    let resolveProfile1Courses!: (value: unknown) => void
    let listCoursesCalls = 0

    mocks.invoke.mockImplementation(async (cmd) => {
      if (cmd === 'list_settings') return store.map((e) => ({ ...e }))
      if (cmd === 'hydrate_catalog_courses') return 0
      if (cmd === 'list_courses') {
        listCoursesCalls++
        if (listCoursesCalls === 1) {
          return new Promise((resolve) => {
            resolveProfile1Courses = resolve
          })
        }
        return [{ id: 'c-p2', title: 'Profile 2 Course', kind: 'course', skill_ids: [] }]
      }
      return null
    })

    const { clearSettingsCache } = await import('@/composables/useSettings')
    const { default: CoursesIndex } = await import('./Index.vue')
    const wrapper = mountCoursesIndex(CoursesIndex)
    await flushPromises()

    // Switch profile while Profile 1's list_courses is still pending.
    clearSettingsCache()
    activeProfileIdRef.value = 'profile-2'
    await flushPromises()

    // Resolve the stale Profile 1 response after Profile 2 has already loaded.
    resolveProfile1Courses([{ id: 'c-p1', title: 'Stale Profile 1 Course', kind: 'course', skill_ids: [] }])
    await flushPromises()

    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual([
      'Profile 2 Course',
    ])
  })
})
