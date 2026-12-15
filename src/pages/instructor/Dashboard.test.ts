import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { computed, ref } from 'vue'
import Dashboard from './Dashboard.vue'
import instructor from '@/locales/en/instructor.json'
import common from '@/locales/en/common.json'
import { clearUnregisteredRolePreferenceFallback } from '@/utils/rolePreferences'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  push: vi.fn(),
  roles: ['learner', 'instructor', 'parent'] as string[],
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: mocks.push }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: vi.fn() }))
vi.mock('@/composables/useAccountStatus', () => ({
  useAccountStatus: () => ({
    roles: computed(() => mocks.roles),
  }),
}))
vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({ byKey: computed(() => new Map()) }),
  useSetting: () => ({
    value: null,
    ref: ref(null),
    set: vi.fn(),
    reset: vi.fn(),
  }),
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

function mountDashboard() {
  return mount(Dashboard, {
    global: {
      plugins: [createI18n({ legacy: false, locale: 'en', messages: { en: { instructor, common } } })],
    },
  })
}

beforeEach(() => {
  clearUnregisteredRolePreferenceFallback()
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

    // Default sort: most recent activity (Beta Geometry, Alpha Algebra, Draft Physics).
    expect(wrapper.findAll('[data-testid="instructor-course-row"]').map((r) => r.text())).toEqual([
      expect.stringContaining('Beta Geometry'),
      expect.stringContaining('Alpha Algebra'),
      expect.stringContaining('Draft Physics'),
    ])

    await wrapper.get('[data-testid="instructor-prefs-toggle"]').trigger('click')
    const panel = wrapper.get('[data-testid="instructor-prefs-panel"]')
    expect(panel.text()).toContain(instructor.dashboard.preferences.multiRoleNote)
    expect(panel.findAll('[data-provenance="inherited_default"]').length).toBe(3)

    // Change sort to pending_reviews -> Alpha Algebra (5) first.
    await wrapper.get('[data-testid="instructor-sort-select"]').setValue('pending_reviews')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="instructor-course-row"]')[0]?.text()).toContain('Alpha Algebra')

    // Change density to compact.
    await wrapper.get('[data-testid="instructor-density-select"]').setValue('compact')
    await flushPromises()
    expect(wrapper.get('table').attributes('data-density')).toBe('compact')

    // Hide draft courses -> Draft Physics hidden and notice shown.
    await wrapper.get('[data-testid="instructor-show-drafts-switch"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="instructor-course-row"]')).toHaveLength(2)
    expect(wrapper.find('[data-testid="instructor-hidden-drafts-note"]').exists()).toBe(true)
    expect(panel.findAll('[data-provenance="custom_override"]').length).toBe(3)

    // Reset all restores defaults.
    await wrapper.get('[data-testid="instructor-prefs-reset-all"]').trigger('click')
    await flushPromises()
    expect(wrapper.findAll('[data-testid="instructor-course-row"]')).toHaveLength(3)
    expect(wrapper.get('table').attributes('data-density')).toBe('comfortable')
    expect(panel.findAll('[data-provenance="inherited_default"]').length).toBe(3)
  })
})
