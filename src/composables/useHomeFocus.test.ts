import { describe, expect, it, vi } from 'vitest'
import type { Goal, LearningPath } from '@/types'

const locked = vi.hoisted(() => ({ callbacks: [] as (() => void)[] }))
vi.mock('./useProfiles', () => ({ onProfileLocked: (cb: () => void) => { locked.callbacks.push(cb) } }))

import { courseServesGoal, useHomeFocus } from './useHomeFocus'

const goal: Goal = { id: 'g', label: 'Read a map', goal_skill_ids: ['maps'], created_at: '' }
const path: LearningPath = {
  goal_skill_ids: ['maps'], total: 2, earned_count: 0,
  steps: [
    { skill_id: 'contours', name: 'Contours', bloom_level: 'apply', subject_name: null, status: 'available', is_goal: false, prerequisite_ids: [], course_recs: [{ id: 'recommended', title: 'Hills' }] },
    { skill_id: 'maps', name: 'Maps', bloom_level: 'apply', subject_name: null, status: 'locked', is_goal: true, prerequisite_ids: ['contours'], course_recs: [] },
  ],
}

describe('courseServesGoal', () => {
  it.each([
    ['teaches the goal skill', { id: 'a', skill_ids: ['maps'] }, true],
    ['teaches a skill on the path', { id: 'a', skill_ids: ['contours'] }, true],
    ['is recommended by the path', { id: 'recommended', skill_ids: null }, true],
    ['teaches something else', { id: 'a', skill_ids: ['weather'] }, false],
    ['names no skills', { id: 'a', skill_ids: null }, false],
  ])('a course that %s', (_, course, expected) => {
    expect(courseServesGoal(course, goal, path)).toBe(expected)
  })

  it('claims only the goal skills until the path has loaded', () => {
    expect(courseServesGoal({ id: 'a', skill_ids: ['maps'] }, goal)).toBe(true)
    expect(courseServesGoal({ id: 'a', skill_ids: ['contours'] }, goal)).toBe(false)
  })
})

it('forgets the goal and leaves focus when the profile locks', () => {
  const { homeGoalId, homeFocused } = useHomeFocus()
  homeGoalId.value = 'g'
  homeFocused.value = true
  for (const callback of locked.callbacks) callback()
  expect(homeGoalId.value).toBeNull()
  expect(homeFocused.value).toBe(false)
})
