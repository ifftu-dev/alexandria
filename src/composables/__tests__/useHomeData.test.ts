import { expect, it, vi } from 'vitest'
import type { Course } from '@/types'

const { locked } = vi.hoisted(() => ({ locked: [] as (() => void)[] }))
vi.mock('../useProfiles', () => ({ onProfileLocked: (callback: () => void) => { locked.push(callback) } }))

import { useHomeData } from '../useHomeData'

it('keeps what Home showed for the next visit, and forgets every part of it when the profile locks', () => {
  const visit = useHomeData()
  const { current, ...parts } = visit
  const blank = JSON.stringify(Object.values(parts).map(part => part.value))
  visit.loaded.value = true
  visit.courses.value = [{ id: 'private-course' } as Course]
  visit.confidenceLoading.value = false
  visit.guardianChildCount.value = 2
  visit.usernameConflict.value = { username: 'ada', winner_did: 'did:key:other' }
  expect(useHomeData().courses.value.map(course => course.id)).toEqual(['private-course'])
  expect(current()).toBe(true)

  for (const callback of locked) callback()
  expect(JSON.stringify(Object.values(parts).map(part => part.value))).toBe(blank)
  // A read begun before the lock must not write its answer into the next profile's Home.
  expect(current()).toBe(false)
  expect(useHomeData().current()).toBe(true)
})
