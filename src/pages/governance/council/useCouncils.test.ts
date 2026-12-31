import { flushPromises, mount } from '@vue/test-utils'
import { beforeEach, expect, it, vi } from 'vitest'
import { defineComponent, h } from 'vue'
import { useCouncils } from './useCouncils'

const { invoke, refresh } = vi.hoisted(() => ({ invoke: vi.fn(), refresh: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: vi.fn() }))
vi.mock('@/composables/useSkillAtlas', () => ({ useSkillAtlas: () => ({ refresh }) }))
vi.mock('vue-router', () => ({ useRoute: () => ({ query: {} }) }))

const council = (following: boolean, ...statuses: string[]) => ({
  now: 0, can_set_up: false,
  councils: [{ id: 'cs', following, proposals: statuses.map((status, i) => ({ id: `p${i}`, status })) }],
})

beforeEach(() => { vi.clearAllMocks() })

it('reloads the skill map only when the decisions that apply change', async () => {
  let api!: ReturnType<typeof useCouncils>
  invoke.mockResolvedValue(council(true, 'voting'))
  const wrapper = mount(defineComponent({ setup() { api = useCouncils(); return () => h('div') } }))
  await flushPromises()
  expect(refresh).not.toHaveBeenCalled()

  invoke.mockResolvedValue(council(true, 'passed'))
  await api.vote('cs', 'p0', 'for')
  expect(refresh).toHaveBeenCalledTimes(1)

  invoke.mockResolvedValue(council(true, 'passed', 'rejected'))
  await api.vote('cs', 'p1', 'against')
  expect(refresh).toHaveBeenCalledTimes(1)

  invoke.mockResolvedValue(council(false, 'passed', 'rejected'))
  await api.follow('cs', false)
  expect(refresh).toHaveBeenCalledTimes(2)
  wrapper.unmount()
})
