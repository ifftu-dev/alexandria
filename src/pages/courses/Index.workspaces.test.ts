import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import commonLocale from '@/locales/en/common.json'
import coursesLocale from '@/locales/en/courses.json'
import settingsLocale from '@/locales/en/settings.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, cb: () => Promise<void>) => Promise<() => void>>(),
  push: vi.fn(),
}))

const mockRoute = reactive<{ query: Record<string, string> }>({ query: {} })

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('vue-router', () => ({
  useRoute: () => mockRoute,
  useRouter: () => ({ push: mocks.push }),
}))
vi.mock('@/composables/useProfiles', () => ({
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
  mocks.push.mockReset()
  mocks.listen.mockReset().mockResolvedValue(() => {})
  seedStore('all')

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
    if (cmd === 'list_courses') return sampleCourses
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

describe('Courses Index workspace filtering', () => {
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
    await wrapper.get('[data-testid="courses-ws-ws-math-1"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual([
      'Linear Algebra',
      'Quick Matrices',
    ])

    // Compose with kind filter = tutorial -> only Quick Matrices.
    const kindButtons = wrapper.findAll('button[aria-pressed]').filter((b) => !b.attributes('data-testid')?.startsWith('courses-ws-'))
    await kindButtons[2]!.trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="course-card"]').map((c) => c.text())).toEqual(['Quick Matrices'])

    // Switch to empty workspace -> dedicated empty state with All Learning button.
    await wrapper.get('[data-testid="courses-ws-ws-empty-1"]').trigger('click')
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
})
