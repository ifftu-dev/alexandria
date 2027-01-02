import { describe, expect, it } from 'vitest'
import cause from './fixtures/cause.json'
import forecast from './fixtures/forecast.json'
import { PlanError, readPlan } from './model'

const withPicture = (picture: unknown) => ({ ...cause, scenes: [{ ...cause.scenes[0], picture }] })

describe('readPlan', () => {
  it('reads both test courses unchanged', () => {
    expect(readPlan(cause)).toEqual(cause)
    expect(readPlan(forecast)).toEqual(forecast)
  })

  it('drops fields it does not know', () => {
    const plan = readPlan({ ...cause, script: 'alert(1)', scenes: [{ ...cause.scenes[1], onload: 'x' }] })
    expect(JSON.stringify(plan)).not.toMatch(/alert|onload/)
  })

  it.each([
    ['an unknown layout', withPicture({ layout: 'html', body: '<script>' }), /layout/],
    ['a heading past its limit', withPicture({ layout: 'title', heading: 'x'.repeat(91) }), /heading/],
    ['a bar without a value for each series', withPicture({ layout: 'bars', heading: 'h', series: ['a', 'b'], groups: [{ label: 'l', values: [1] }] }), /values/],
    ['a value that is not a number', withPicture({ layout: 'bars', heading: 'h', series: ['a'], groups: [{ label: 'l', values: ['12'] }] }), /number/],
    ['a chart too crowded to read', withPicture({ layout: 'bars', heading: 'h', series: ['a', 'b', 'c'], groups: Array(5).fill({ label: 'l', values: [1, 2, 3] }) }), /12 bars/],
    ['a repeated scene id', { ...cause, scenes: [cause.scenes[0], cause.scenes[0]] }, /twice/],
    ['no scenes', { ...cause, scenes: [] }, /scenes/],
  ])('refuses %s', (_, plan, message) => {
    expect(() => readPlan(plan)).toThrow(PlanError)
    expect(() => readPlan(plan)).toThrow(message)
  })
})
