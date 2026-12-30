import { flushPromises, mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import goalsLocale from '@/locales/en/goals.json'
import commonLocale from '@/locales/en/common.json'
import navLocale from '@/locales/en/nav.json'
import settingsLocale from '@/locales/en/settings.json'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  listen: vi.fn<(event: string, cb: () => Promise<void>) => Promise<() => void>>(),
  push: vi.fn(),
  replace: vi.fn(),
}))

vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: mocks.listen }))
vi.mock('@/composables/useSkillBloom', () => ({
  useSkillBloom: () => ({ earned: () => null, aim: () => null, known: () => false, name: () => '' }),
}))
vi.mock('vue-router', () => ({
  useRoute: () => ({ path: '/goals', query: {}, hash: '' }),
  useRouter: () => ({ push: mocks.push, replace: mocks.replace }),
}))
vi.mock('@/composables/useProfiles', () => ({
  useProfiles: () => ({
    activeProfileId: ref<string | null>('profile-1'),
    isLockBlocked: ref(false),
  }),
  onProfileLocked: vi.fn(() => () => {}),
  onProfileReady: vi.fn(() => () => {}),
}))
vi.mock('@/composables/useAssessment', () => ({
  useAssessment: () => ({
    planGoal: vi.fn(async () => ({ steps: [] })),
  }),
}))
vi.mock('@/composables/useChatOffers', () => ({
  useChatOfferList: vi.fn(),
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
        goals: goalsLocale,
        common: commonLocale,
        nav: navLocale,
        settings: settingsLocale,
      },
    },
  })
}

beforeEach(() => {
  vi.resetModules()
  mocks.push.mockReset()
  mocks.replace.mockReset()
  mocks.listen.mockReset().mockResolvedValue(() => {})

  const goals = [
    { id: 'goal-1', label: 'Systems Engineer', goal_skill_ids: ['s-1'], created_at: '2026-01-01T00:00:00Z' },
    { id: 'goal-2', label: 'Music Composer', goal_skill_ids: ['s-2'], created_at: '2026-01-01T00:00:00Z' },
  ]
  const workspaces = [
    {
      id: 'ws-eng-1',
      name: 'Engineering',
      description: '',
      color: 'indigo',
      course_ids: [],
      goal_ids: ['goal-1'],
      classroom_ids: [],
      created_at: '2026-01-01T00:00:00Z',
    },
    {
      id: 'ws-empty-1',
      name: 'No Goals',
      description: '',
      color: 'amber',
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
      key: 'learner.targets',
      kind: 'json',
      category: 'Learner',
      default_value: '[]',
      current_value: JSON.stringify(goals),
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
    if (cmd === 'compute_learning_path') {
      return { earned_count: 0, total: 1, steps: [{ skill_id: 's-1', name: 'Basics', status: 'available' }] }
    }
    return null
  })
})

/** Switching lives in the app's top bar, outside this page. */
async function switchWorkspace(id: string) {
  const { useWorkspaces } = await import('@/composables/useWorkspaces')
  await useWorkspaces().switchWorkspace(id)
}

describe('Goals Index workspace filtering', () => {
  it('filters goals by active workspace and restores all goals on All Learning', async () => {
    const { default: GoalsIndex } = await import('./Index.vue')
    const wrapper = mount(GoalsIndex, {
      global: {
        plugins: [buildI18n()],
        stubs: {
          LearningPathView: true,
          GoalsSection: true,
          KnownSkillsSection: true,
        },
      },
    })
    await flushPromises()

    expect(wrapper.findAll('[data-goal-card]')).toHaveLength(2)

    await switchWorkspace('ws-eng-1')
    await flushPromises()

    const filteredCards = wrapper.findAll('[data-goal-card]')
    expect(filteredCards).toHaveLength(1)
    expect(filteredCards[0]!.text()).toContain('Systems Engineer')

    await switchWorkspace('ws-empty-1')
    await flushPromises()

    expect(wrapper.findAll('[data-goal-card]')).toHaveLength(0)
    expect(wrapper.find('[data-testid="goals-workspace-empty"]').exists()).toBe(true)

    await wrapper.get('[data-testid="goals-workspace-show-all"]').trigger('click')
    await flushPromises()

    expect(wrapper.findAll('[data-goal-card]')).toHaveLength(2)
  })
})
