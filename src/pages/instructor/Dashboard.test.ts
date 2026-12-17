import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import Dashboard from './Dashboard.vue'
import instructor from '@/locales/en/instructor.json'
import common from '@/locales/en/common.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  roles: ['learner', 'instructor', 'parent'] as string[],
  failNextSet: false,
}))

const mockEntries = ref(new Map<string, SettingEntry>())
const mockReady = ref(true)
const mockLoading = ref(false)

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: vi.fn() }))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    roles: computed(() => mocks.roles),
    status: computed(() => ({ roles: mocks.roles, activation_state: 'active' })),
  }),
}))
vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({
    byKey: computed(() => mockEntries.value),
    ready: mockReady,
    loading: mockLoading,
  }),
  useSetting: <T>(key: string) => {
    const local = computed<T | null>(() => {
      const entry = mockEntries.value.get(key)
      if (!entry) return null
      if (entry.kind === 'bool') return (entry.current_value === 'true') as T
      return entry.current_value as T
    })
    return {
      get value() {
        return local.value
      },
      ref: local,
      set: async (next: T) => {
        if (mocks.failNextSet) {
          mocks.failNextSet = false
          throw new Error('backend write failed')
        }
        const existing = mockEntries.value.get(key)
        if (existing) {
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: String(next), is_default: false })
          mockEntries.value = copy
        }
      },
      reset: async () => {
        const existing = mockEntries.value.get(key)
        if (existing) {
          const copy = new Map(mockEntries.value)
          copy.set(key, { ...existing, current_value: existing.default_value, is_default: true })
          mockEntries.value = copy
        }
      },
    }
  },
}))

const sampleCourses = [
  {
    course_id: 'c1',
    title: 'Beta Geometry',
    kind: 'course',
    status: 'published',
    enrollment_count: 10,
    completed_count: 5,
    avg_score: 0.8,
    pending_reviews: 1,
    last_activity: '2026-12-10 10:00:00',
  },
  {
    course_id: 'c2',
    title: 'Alpha Algebra',
    kind: 'course',
    status: 'published',
    enrollment_count: 25,
    completed_count: 20,
    avg_score: 0.9,
    pending_reviews: 5,
    last_activity: '2026-12-09 10:00:00',
  },
  {
    course_id: 'c3',
    title: 'Draft Physics',
    kind: 'tutorial',
    status: 'draft',
    enrollment_count: 0,
    completed_count: 0,
    avg_score: null,
    pending_reviews: 0,
    last_activity: null,
  },
]

function seedInstructorRegistry() {
  mockEntries.value = new Map<string, SettingEntry>([
    [
      'instructor.dashboard_density',
      {
        key: 'instructor.dashboard_density',
        scope: 'sync',
        category: 'Instructor',
        label: '',
        description: '',
        kind: 'string',
        default_value: 'comfortable',
        current_value: 'comfortable',
        is_default: true,
      },
    ],
    [
      'instructor.dashboard_sort',
      {
        key: 'instructor.dashboard_sort',
        scope: 'sync',
        category: 'Instructor',
        label: '',
        description: '',
        kind: 'string',
        default_value: 'recent_activity',
        current_value: 'recent_activity',
        is_default: true,
      },
    ],
    [
      'instructor.dashboard_show_drafts',
      {
        key: 'instructor.dashboard_show_drafts',
        scope: 'sync',
        category: 'Instructor',
        label: '',
        description: '',
        kind: 'bool',
        default_value: 'true',
        current_value: 'true',
        is_default: true,
      },
    ],
  ])
}

function mountDashboard() {
  return mount(Dashboard, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { instructor, common } } })],
    },
  })
}

beforeEach(() => {
  seedInstructorRegistry()
  mockReady.value = true
  mockLoading.value = false
  mocks.failNextSet = false
  mocks.invoke.mockReset()
  mocks.push.mockReset()
  mocks.roles = ['learner', 'instructor', 'parent']
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === 'instructor_overview') return sampleCourses
    if (cmd === 'instructor_inbox') return [{ id: 'rev-1' }]
    throw new Error(cmd)
  })
})

describe('Instructor Dashboard preferences', () => {
  it('applies instructor-scoped sort, density, and draft filter with custom override badges and reset', async () => {
    const wrapper = mountDashboard()
    await flushPromises()

    expect(wrapper.findAll('[data-testid="instructor-course-row"]').map((r) => r.text())).toEqual([
      expect.stringContaining('Beta Geometry'),
      expect.stringContaining('Alpha Algebra'),
      expect.stringContaining('Draft Physics'),
    ])

    await wrapper.get('[data-testid="instructor-prefs-toggle"]').trigger('click')
    const panel = wrapper.get('[data-testid="instructor-prefs-panel"]')
    expect(panel.text()).toContain(instructor.dashboard.preferences.multiRoleNote)
    expect(panel.findAll('[data-provenance="inherited_default"]').length).toBe(3)

    await wrapper.get('[data-testid="instructor-sort-select"]').setValue('pending_reviews')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="instructor-course-row"]')[0]?.text()).toContain('Alpha Algebra')

    await wrapper.get('[data-testid="instructor-density-select"]').setValue('compact')
    await flushPromises()
    expect(wrapper.get('table').attributes('data-density')).toBe('compact')

    await wrapper.get('[data-testid="instructor-show-drafts-switch"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="instructor-course-row"]')).toHaveLength(2)
    expect(wrapper.find('[data-testid="instructor-hidden-drafts-note"]').exists()).toBe(true)
    expect(panel.findAll('[data-provenance="custom_override"]').length).toBe(3)

    await wrapper.get('[data-testid="instructor-prefs-reset-all"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="instructor-course-row"]')).toHaveLength(3)
    expect(wrapper.get('table').attributes('data-density')).toBe('comfortable')
    expect(panel.findAll('[data-provenance="inherited_default"]').length).toBe(3)
  })

  it('disables preference controls while loading and surfaces save failures honestly', async () => {
    mockReady.value = false
    mockLoading.value = true
    mockEntries.value = new Map()

    const wrapper = mountDashboard()
    await flushPromises()
    await wrapper.get('[data-testid="instructor-prefs-toggle"]').trigger('click')

    expect(wrapper.find('[data-testid="instructor-prefs-loading"]').exists()).toBe(true)
    expect(wrapper.get('[data-testid="instructor-sort-select"]').attributes('disabled')).toBeDefined()

    // Once loaded, a backend write failure surfaces an alert without mutating the table.
    seedInstructorRegistry()
    mockReady.value = true
    mockLoading.value = false
    await flushPromises()

    mocks.failNextSet = true
    await wrapper.get('[data-testid="instructor-density-select"]').setValue('compact')
    await flushPromises()
    expect(wrapper.get('[role="alert"]').text()).toContain('backend write failed')
    expect(wrapper.get('table').attributes('data-density')).toBe('comfortable')
  })
})
