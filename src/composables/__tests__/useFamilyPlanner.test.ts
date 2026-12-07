import { expect, it, vi } from 'vitest'
import { useFamilyPlanner } from '../useFamilyPlanner'

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), lock: () => {} }))
vi.mock('../useProfiles', () => ({
  onProfileLocked: (fn: () => void) => {
    mocks.lock = fn
  },
}))
vi.mock('../useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))

it('keeps the selected week if an earlier read arrives late, and clears it on lock', async () => {
  const planner = useFamilyPlanner()
  const snapshot = (duration_minutes: number) => ({
    duration_minutes,
    activities: [],
    carry_over: [],
    observations: [],
    goals: [],
    children: [],
  })
  let resolve!: (data: ReturnType<typeof snapshot>) => void
  mocks.invoke
    .mockReturnValueOnce(
      new Promise((r) => {
        resolve = r
      }),
    )
    .mockResolvedValueOnce(snapshot(15))
  const earlier = planner.load('2026-12-07')
  await planner.load('2026-12-14')
  resolve(snapshot(30))
  await earlier
  expect(planner.week.value?.duration_minutes).toBe(15)
  mocks.lock()
  expect(planner.week.value).toBeNull()
})
