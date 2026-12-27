import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { SettingEntry } from '@/composables/useSettings'
import classroomsLocale from '@/locales/en/classrooms.json'
import commonLocale from '@/locales/en/common.json'
import settingsLocale from '@/locales/en/settings.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, cb: () => Promise<void>) => Promise<() => void>>(),
  push: vi.fn(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mocks.push, currentRoute: { value: { query: {} } } }),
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
        classrooms: classroomsLocale,
        common: commonLocale,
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
      id: 'ws-physics-1',
      name: 'Physics Focus',
      description: '',
      color: 'indigo',
      course_ids: [],
      goal_ids: [],
      classroom_ids: ['room-1'],
      created_at: '2026-01-01T00:00:00Z',
    },
    {
      id: 'ws-empty-1',
      name: 'No Rooms',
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
      key: 'classrooms.classroom_overrides',
      kind: 'json',
      category: 'Classrooms',
      default_value: '{}',
      current_value: '{}',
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
    if (cmd === 'classroom_list') {
      return [
        { id: 'room-1', name: 'Physics Lab', my_role: 'member', member_count: 5 },
        { id: 'room-2', name: 'History Seminar', my_role: 'member', member_count: 8 },
      ]
    }
    return null
  })
})

/** Switching lives in the app's top bar, outside this page. */
async function switchWorkspace(id: string) {
  const { useWorkspaces } = await import('@/composables/useWorkspaces')
  await useWorkspaces().switchWorkspace(id)
}

describe('Classrooms Index workspace filtering', () => {
  it('filters classrooms by active workspace membership and restores all on All Learning', async () => {
    const { default: ClassroomsIndex } = await import('./Index.vue')
    const wrapper = mount(ClassroomsIndex, {
      global: {
        plugins: [buildI18n()],
        stubs: {
          RouterLink: { template: '<a v-bind="$attrs"><slot /></a>' },
        },
      },
    })
    await flushPromises()

    expect(wrapper.findAll('[data-testid="classroom-card"]')).toHaveLength(2)

    await switchWorkspace('ws-physics-1')
    await flushPromises()

    const filteredCards = wrapper.findAll('[data-testid="classroom-card"]')
    expect(filteredCards).toHaveLength(1)
    expect(filteredCards[0]!.text()).toContain('Physics Lab')

    await switchWorkspace('ws-empty-1')
    await flushPromises()

    expect(wrapper.findAll('[data-testid="classroom-card"]')).toHaveLength(0)
    expect(wrapper.find('[data-testid="classrooms-workspace-empty"]').exists()).toBe(true)

    await wrapper.get('[data-testid="classrooms-workspace-show-all"]').trigger('click')
    await flushPromises()

    expect(wrapper.findAll('[data-testid="classroom-card"]')).toHaveLength(2)
  })
})
