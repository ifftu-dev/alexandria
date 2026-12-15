import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import settingsLocale from '@/locales/en/settings.json'
import commonLocale from '@/locales/en/common.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, cb: () => Promise<void>) => Promise<() => void>>(),
  activeProfileId: { value: 'profile-1' as string | null },
  profileLockedCallbacks: [] as Array<() => void>,
  failListSettings: false,
  failListCourses: false,
  failListClassrooms: false,
  failNextSetSetting: false,
}))

const activeProfileIdRef = ref<string | null>('profile-1')

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({
    activeProfileId: activeProfileIdRef,
  }),
  onProfileReady: vi.fn(() => () => {}),
  onProfileLocked: (cb: () => void) => {
    mocks.profileLockedCallbacks.push(cb)
    return () => {
      const idx = mocks.profileLockedCallbacks.indexOf(cb)
      if (idx >= 0) mocks.profileLockedCallbacks.splice(idx, 1)
    }
  },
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
let coursesFixture = [
  { id: 'course-1', title: 'Linear Algebra', kind: 'course' },
  { id: 'course-2', title: 'World History', kind: 'course' },
]
let classroomsFixture = [
  { id: 'room-1', name: 'Physics Lab', my_role: 'member', member_count: 5 },
]

function buildI18n() {
  return createI18n({
    legacy: false,
    locale: 'en',
    messages: {
      en: {
        settings: settingsLocale,
        common: commonLocale,
      },
    },
  })
}

function seedStore(opts?: {
  workspaces?: unknown[]
  activeId?: string
  goals?: unknown[]
}) {
  const wsJson = JSON.stringify(opts?.workspaces ?? [])
  const goalsJson = JSON.stringify(
    opts?.goals ?? [
      { id: 'goal-1', label: 'Backend Engineer', goal_skill_ids: ['s-1'], created_at: '2026-01-01T00:00:00Z' },
    ],
  )
  store = [
    makeEntry({
      key: 'workspaces.list',
      kind: 'json',
      default_value: '[]',
      current_value: wsJson,
      is_default: wsJson === '[]',
    }),
    makeEntry({
      key: 'workspaces.active_id',
      scope: 'device',
      default_value: 'all',
      current_value: opts?.activeId ?? 'all',
      is_default: (opts?.activeId ?? 'all') === 'all',
    }),
    makeEntry({
      key: 'learner.targets',
      kind: 'json',
      category: 'Learner',
      default_value: '[]',
      current_value: goalsJson,
      is_default: goalsJson === '[]',
    }),
  ]
}

beforeEach(() => {
  vi.resetModules()
  mocks.profileLockedCallbacks.length = 0
  mocks.failListSettings = false
  mocks.failListCourses = false
  mocks.failListClassrooms = false
  mocks.failNextSetSetting = false
  activeProfileIdRef.value = 'profile-1'
  coursesFixture = [
    { id: 'course-1', title: 'Linear Algebra', kind: 'course' },
    { id: 'course-2', title: 'World History', kind: 'course' },
  ]
  classroomsFixture = [
    { id: 'room-1', name: 'Physics Lab', my_role: 'member', member_count: 5 },
  ]
  seedStore()

  mocks.listen.mockReset().mockResolvedValue(() => {})
  mocks.invoke.mockReset().mockImplementation(async (cmd, args) => {
    if (cmd === 'list_settings') {
      if (mocks.failListSettings) throw new Error('settings failed')
      return store.map((e) => ({ ...e }))
    }
    if (cmd === 'set_setting' && args) {
      if (mocks.failNextSetSetting) {
        mocks.failNextSetSetting = false
        throw new Error('save failed')
      }
      const target = store.find((e) => e.key === args.key)
      if (target) {
        target.current_value = String(args.value)
        target.is_default = target.current_value === target.default_value
      }
      return null
    }
    if (cmd === 'list_courses') {
      if (mocks.failListCourses) throw new Error('courses failed')
      return coursesFixture
    }
    if (cmd === 'classroom_list') {
      if (mocks.failListClassrooms) throw new Error('classrooms failed')
      return classroomsFixture
    }
    return null
  })
})

describe('WorkspacesPanel', () => {
  it('hydrates settings on mount so goals are immediately available in the editor', async () => {
    seedStore({
      workspaces: [
        {
          id: 'ws-stem-1',
          name: 'STEM',
          description: '',
          color: 'indigo',
          course_ids: ['course-1'],
          goal_ids: ['goal-1'],
          classroom_ids: ['room-1'],
          created_at: '2026-01-01T00:00:00Z',
        },
      ],
    })

    const { default: WorkspacesPanel } = await import('./WorkspacesPanel.vue')
    const wrapper = mount(WorkspacesPanel, {
      global: { plugins: [buildI18n()] },
    })
    await flushPromises()

    await wrapper.get('[data-testid="workspace-manage-ws-stem-1"]').trigger('click')
    await flushPromises()

    const goalsSection = wrapper.get('[data-testid="workspace-edit-goals"]')
    expect(goalsSection.text()).toContain('Backend Engineer')
    const goalCheckbox = goalsSection.get('input[type="checkbox"]')
    expect((goalCheckbox.element as HTMLInputElement).checked).toBe(true)
  })

  it('prunes stale deleted item ids on save when lists loaded cleanly', async () => {
    seedStore({
      workspaces: [
        {
          id: 'ws-stale-1',
          name: 'Stale View',
          description: '',
          color: 'indigo',
          course_ids: ['course-1', 'deleted-course'],
          goal_ids: ['deleted-goal'],
          classroom_ids: ['room-1'],
          created_at: '2026-01-01T00:00:00Z',
        },
      ],
    })

    const { default: WorkspacesPanel } = await import('./WorkspacesPanel.vue')
    const wrapper = mount(WorkspacesPanel, {
      global: { plugins: [buildI18n()] },
    })
    await flushPromises()

    await wrapper.get('[data-testid="workspace-manage-ws-stale-1"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="workspace-stale-items-note"]').exists()).toBe(true)

    await wrapper.get('[data-testid="workspace-save-btn"]').trigger('click')
    await flushPromises()

    const saved = JSON.parse(store.find((e) => e.key === 'workspaces.list')!.current_value)
    expect(saved[0].course_ids).toEqual(['course-1'])
    expect(saved[0].goal_ids).toEqual([])
    expect(saved[0].classroom_ids).toEqual(['room-1'])
  })

  it('shows load error and preserves existing course_ids on save when list_courses fails', async () => {
    mocks.failListCourses = true
    seedStore({
      workspaces: [
        {
          id: 'ws-keep-1',
          name: 'Keep Courses',
          description: '',
          color: 'indigo',
          course_ids: ['course-1'],
          goal_ids: ['goal-1'],
          classroom_ids: ['room-1'],
          created_at: '2026-01-01T00:00:00Z',
        },
      ],
    })

    const { default: WorkspacesPanel } = await import('./WorkspacesPanel.vue')
    const wrapper = mount(WorkspacesPanel, {
      global: { plugins: [buildI18n()] },
    })
    await flushPromises()

    await wrapper.get('[data-testid="workspace-manage-ws-keep-1"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="workspace-courses-error"]').exists()).toBe(true)

    await wrapper.get('[data-testid="workspace-save-btn"]').trigger('click')
    await flushPromises()

    const saved = JSON.parse(store.find((e) => e.key === 'workspaces.list')!.current_value)
    expect(saved[0].course_ids).toEqual(['course-1'])
  })

  it('surfaces action and settings load errors cleanly and recovers on retry', async () => {
    mocks.failListSettings = true
    const { default: WorkspacesPanel } = await import('./WorkspacesPanel.vue')
    const wrapper = mount(WorkspacesPanel, {
      global: { plugins: [buildI18n()] },
    })
    await flushPromises()

    expect(wrapper.find('[data-testid="workspace-settings-error"]').exists()).toBe(true)

    mocks.failListSettings = false
    await wrapper.get('[data-testid="workspace-retry-btn"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="workspace-settings-error"]').exists()).toBe(false)

    mocks.failNextSetSetting = true
    await wrapper.get('#ws-new-name').setValue('Broken Save')
    await wrapper.get('[data-testid="workspace-create-btn"]').trigger('click')
    await flushPromises()

    expect(wrapper.find('[data-testid="workspace-action-error"]').exists()).toBe(true)
  })

  it('resets open editor and reloads items when active profile changes', async () => {
    seedStore({
      workspaces: [
        {
          id: 'ws-p1',
          name: 'Profile 1 WS',
          description: '',
          color: 'indigo',
          course_ids: ['course-1'],
          goal_ids: ['goal-1'],
          classroom_ids: ['room-1'],
          created_at: '2026-01-01T00:00:00Z',
        },
      ],
    })

    const { clearSettingsCache } = await import('@/composables/useSettings')
    const { default: WorkspacesPanel } = await import('./WorkspacesPanel.vue')
    const wrapper = mount(WorkspacesPanel, {
      global: { plugins: [buildI18n()] },
    })
    await flushPromises()

    await wrapper.get('[data-testid="workspace-manage-ws-p1"]').trigger('click')
    await flushPromises()
    expect(wrapper.find('[data-testid="workspace-edit-name"]').exists()).toBe(true)

    // Lock Profile 1 and switch to Profile 2
    for (const cb of [...mocks.profileLockedCallbacks]) cb()
    clearSettingsCache()
    coursesFixture = [{ id: 'course-p2', title: 'Profile 2 Course', kind: 'course' }]
    classroomsFixture = [{ id: 'room-p2', name: 'Profile 2 Room', my_role: 'member', member_count: 2 }]
    seedStore({
      workspaces: [
        {
          id: 'ws-p2',
          name: 'Profile 2 WS',
          description: '',
          color: 'emerald',
          course_ids: ['course-p2'],
          goal_ids: [],
          classroom_ids: ['room-p2'],
          created_at: '2026-01-02T00:00:00Z',
        },
      ],
    })
    activeProfileIdRef.value = 'profile-2'
    await flushPromises()

    expect(wrapper.find('[data-testid="workspace-edit-name"]').exists()).toBe(false)
    expect(wrapper.find('[data-testid="workspace-card-ws-p2"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="workspace-card-ws-p1"]').exists()).toBe(false)
  })
})
