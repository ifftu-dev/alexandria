import { expect, test } from 'vitest'
import { flightPoint, markShape } from './launchOpening'

test('the flight starts and ends exactly on its two points, and rises before it crosses', () => {
  const from = { x: 201, y: 437 }
  const to = { x: 35, y: 98 }
  expect(flightPoint(from, to, 0)).toEqual(from)
  expect(flightPoint(from, to, 1)).toEqual(to)
  const half = flightPoint(from, to, 0.5)
  expect(half.x).toBeCloseTo(150)
  expect(half.y).toBeCloseTo(224.75)
})

test('the docked mark is the header logo, drawn at twice its size', () => {
  expect(markShape(0)).toEqual({ outline: 'M32 6 8 18V46L32 58 56 46V18L32 6Z', branches: 'M32 18V46M16 26l16 8 16-8', stroke: 3 })
  // BrandLockup: M16 2 4 8v16l12 6 12-6V8, stroke 2, on a 32 grid.
  expect(markShape(1)).toEqual({ outline: 'M32 4 8 16V48L32 60 56 48V16L32 4Z', branches: 'M32 16V48M16 24l16 8 16-8', stroke: 4 })
})
