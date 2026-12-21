import { expect, it, vi } from 'vitest'
import type { Goal, GoalBadgeChoice } from '@/types'
import { goalBadgeArtwork, resolveGoalBadge } from '@/utils/goalBadge'
import { clearSettingsCache, useSettings } from '../useSettings'
import { useGoals } from '../useGoals'

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))
vi.mock('../useAutomationEvents', () => ({ emitLearningGoalAdded: vi.fn() }))

it('stores a badge with its goal and clears it on profile change, even for a matching goal ID', async () => {
  const goal: Goal = { id: 'legacy-goal', label: 'Algorithms', goal_skill_ids: ['sorting'], created_at: '2026-01-01' }
  const badge: GoalBadgeChoice = { family: 'star', seed: 'saved-crest' }
  const stored = { first: JSON.stringify([goal]), second: JSON.stringify([goal]) }
  let profile: keyof typeof stored = 'first'
  invoke.mockImplementation(async (command, args) => {
    if (command === 'set_setting' && args.key === 'learner.targets') {
      stored[profile] = args.value
      return
    }
    if (command === 'list_settings') {
      return [{ key: 'learner.targets', kind: 'json', current_value: stored[profile] }]
    }
    throw new Error(command)
  })

  const { goals, updateGoal } = useGoals()
  const settings = useSettings()
  await settings.initialize()
  const fallback = resolveGoalBadge(goal.id)
  const fallbackArt = goalBadgeArtwork(fallback)
  expect(resolveGoalBadge(goals.value[0]!.id, goals.value[0]!.badge)).toEqual(fallback)

  await updateGoal(goal.id, { badge })
  expect(goals.value).toEqual([{ ...goal, badge }])

  clearSettingsCache()
  expect(goals.value).toEqual([])
  profile = 'second'
  await settings.initialize()
  expect(goals.value).toEqual([goal])
  expect(goalBadgeArtwork(resolveGoalBadge(goals.value[0]!.id, goals.value[0]!.badge))).toEqual(fallbackArt)

  clearSettingsCache()
  profile = 'first'
  await settings.initialize()
  expect(goals.value).toEqual([{ ...goal, badge }])
  clearSettingsCache()
})
