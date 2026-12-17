import { expect, it } from 'vitest'
import { compile, compileSystem, evaluate, formatMathPreview } from './expr.js'
import shared from '../expr-vectors.json'

const value = (source, x = 0, opts) => {
  const result = evaluate(source, x, opts)
  if (!result.ok) throw new Error(`${source}: ${result.error.message}`)
  return result.value
}

// The grader's Rust parser runs the same file.
it.each(shared.vectors)('shared vector $expr', (v) => {
  const result = evaluate(v.expr, v.x ?? 0, { angle: v.angle ?? 'rad' })
  if ('error' in v) {
    expect(result).toEqual({ ok: false, error: { message: v.error, at: v.at } })
  } else if (v.value === null) {
    expect(result.ok && !Number.isFinite(result.value)).toBe(true)
  } else {
    expect(result.ok, result.error?.message).toBe(true)
    const tolerance = shared.tolerance * Math.max(1, Math.abs(v.value))
    expect(Math.abs(result.value - v.value)).toBeLessThanOrEqual(tolerance)
  }
})

it('evaluates numbers, x and addition', () => {
  expect(value('2+3')).toBe(5)
  expect(value('x+1.5', 2)).toBe(3.5)
  const f = compile('x+x')
  expect(f.ok && f.fn(4)).toBe(8)
})

it('follows the usual precedence', () => {
  expect(value('2+3*4')).toBe(14)
  expect(value('10-4-3')).toBe(3)
  expect(value('12/3/2')).toBe(2)
  expect(value('-x^2', 3)).toBe(-9)
  expect(value('2^3^2')).toBe(512)
  expect(value('2^-1')).toBe(0.5)
  expect(value('--x', 2)).toBe(2)
  expect(value('4-+1')).toBe(3)
})

it('accepts display symbols and keyboard ASCII alike', () => {
  expect(value('6×2−8÷4')).toBe(10)
  expect(value('6*2-8/4')).toBe(10)
  expect(value('−x', 2)).toBe(-2)
  expect(value('π')).toBe(Math.PI)
  expect(value('pi')).toBe(Math.PI)
  expect(value('√9')).toBe(3)
  expect(value('sqrt(9)')).toBe(3)
  expect(value('Sin(0)')).toBe(0)
})

it('groups with brackets and calls functions', () => {
  expect(value('(2+3)*4')).toBe(20)
  expect(value('e')).toBe(Math.E)
  expect(value('ln(e)')).toBe(1)
  expect(value('log(1000)')).toBeCloseTo(3, 12)
  expect(value('exp(1)')).toBe(Math.E)
  expect(value('abs(-3)')).toBe(3)
  expect(value('root(3, 27)')).toBeCloseTo(3, 12)
  expect(value('root(3, -8)')).toBeCloseTo(-2, 12)
  expect(Number.isNaN(value('root(2, -4)'))).toBe(true)
  expect(value('asin(1)')).toBeCloseTo(Math.PI / 2, 12)
  expect(value('cos(π)')).toBe(-1)
})

it('multiplies implicitly', () => {
  expect(value('2x', 3)).toBe(6)
  expect(value('2sin(x)', Math.PI / 2)).toBe(2)
  expect(value('(x+1)(x−1)', 3)).toBe(8)
  expect(value('2(x+1)', 3)).toBe(8)
  expect(value('x(x+1)', 3)).toBe(12)
  expect(value('2πx', 1)).toBeCloseTo(2 * Math.PI, 12)
  expect(value('xsin(x)', Math.PI / 2)).toBeCloseTo(Math.PI / 2, 12)
  expect(value('ex', 2)).toBe(2 * Math.E)
  expect(value('3√x', 4)).toBe(6)
  // Implicit products bind like ×: 2x^2 is 2(x²), 1/2x is (1/2)x.
  expect(value('2x^2', 3)).toBe(18)
  expect(value('1/2x', 4)).toBe(2)
})

it('takes factorials, using gamma between the integers', () => {
  expect(value('5!')).toBe(120)
  expect(value('0!')).toBe(1)
  expect(value('x!', 4)).toBe(24)
  expect(value('3!!')).toBe(720)
  expect(value('2^3!')).toBe(64)
  expect(value('-3!')).toBe(-6)
  expect(value('0.5!')).toBeCloseTo(Math.sqrt(Math.PI) / 2, 12)
  expect(value('(-0.5)!')).toBeCloseTo(Math.sqrt(Math.PI), 12)
  expect(value('4.5!')).toBeCloseTo(52.34277778455352, 9)
  expect(Number.isNaN(value('(-2)!'))).toBe(true)
  expect(value('171!')).toBe(Infinity)
})

it('says what is missing and where', () => {
  const cases = [
    ['', 'type a function of x', 0],
    ['  ', 'type a function of x', 0],
    ['2+', 'a number or x after +', 2],
    ['2×', 'a number or x after ×', 2],
    ['2+*3', 'a number or x after +', 2],
    ['x^', 'a number or x after ^', 2],
    ['−', 'a number or x after −', 1],
    ['√', 'a number or x after √', 1],
    ['*2', 'a number or x before *', 0],
    ['!', 'a number or x before !', 0],
    ['(x+1', 'close the bracket', 4],
    ['sin(x', 'close the bracket', 5],
    ['(', 'a number or x inside the brackets', 1],
    ['()', 'a number or x inside the brackets', 1],
    ['sin()', 'a number or x inside the brackets', 4],
    ['x+1)', 'no bracket to close here', 3],
    ['sin', 'an opening bracket after sin', 3],
    ['sin x', 'an opening bracket after sin', 4],
    ['root(2)', 'root needs two values: root(n, x)', 0],
    ['root(2,', 'a number or x after ,', 7],
    ['sin(1, 2)', 'sin takes one value', 0],
    ['2,3', 'a comma only goes inside root(n, x)', 1],
    ['2 3', 'an operator between 2 and 3', 2],
    ['1.2.3', 'one decimal point per number', 0],
    ['.', 'a digit after the decimal point', 0],
    ['2y', 'unknown name y', 1],
    ['cot(x)', 'unknown name cot', 0],
    ['x # 2', 'unexpected #', 2],
  ]
  for (const [source, message, at] of cases) {
    expect(evaluate(source, 1), source).toEqual({ ok: false, error: { message, at } })
  }
})

it('reads trig angles in radians by default, or in degrees', () => {
  const deg = { angle: 'deg' }
  expect(value('sin(30)', 0, deg)).toBeCloseTo(0.5, 12)
  expect(value('cos(x)', 60, deg)).toBeCloseTo(0.5, 12)
  expect(value('tan(45)', 0, deg)).toBeCloseTo(1, 12)
  expect(value('asin(0.5)', 0, deg)).toBeCloseTo(30, 12)
  expect(value('acos(0)', 0, deg)).toBeCloseTo(90, 12)
  expect(value('atan(1)', 0, deg)).toBeCloseTo(45, 12)
  expect(value('sin(30)')).toBeCloseTo(Math.sin(30), 12)
  expect(value('sin(π/6)', 0, { angle: 'rad' })).toBeCloseTo(0.5, 12)
})

it('compiles Desmos 3D saddle + cylindrical surface + sliders via bytecode VM', () => {
  const sys = compileSystem(
    ['z = x^2/a^2 - y^2/b^2', 'a = 2', 'b = 4', 'r = 2 {0 <= θ <= 2π}'],
    { mode: '3d', angle: 'rad' },
  )
  expect(sys.rows.every((r) => r.ok)).toBe(true)
  expect(sys.rows[0].kind).toBe('explicit3d')
  expect(sys.rows[1].kind).toBe('slider')
  expect(sys.rows[2].kind).toBe('slider')
  expect(sys.rows[3].kind).toBe('cylindrical')
  expect(sys.rows[0].fnXY(2, 4)).toBeCloseTo(0, 12) // 4/4 - 16/16 = 0
  expect(sys.rows[0].fnXY(4, 0)).toBeCloseTo(4, 12) // 16/4 = 4
  expect(sys.rows[3].fnTZ(Math.PI, 1)).toBe(2)
  expect(sys.rows[3].thetaMin).toBeCloseTo(0, 12)
  expect(sys.rows[3].thetaMax).toBeCloseTo(Math.PI * 2, 12)
  // Live slider mutation updates bytecode VM with zero recompile
  sys.setSlider('a', 1)
  expect(sys.rows[0].fnXY(4, 0)).toBeCloseTo(16, 12)
})

it('resolves slider ambiguity, named functions, composition, derivatives, integrals, and piecewise', () => {
  const sys = compileSystem(
    [
      'a = 2',
      'f(x) = x^2',
      'g(x) = f(x - a) + 1',
      "y = f'(x)",
      'y = a*sin(x)',
      'y = asin(x)',
      'int(sin(x), 0, pi)',
      'y = {x < 0: -x, x >= 0: x^2}',
    ],
    { mode: 'scientific', angle: 'rad' },
  )
  expect(sys.rows.every((r) => r.ok)).toBe(true)
  expect(sys.rows[2].fn(5)).toBeCloseTo(10, 12) // (5 - 2)^2 + 1
  expect(sys.rows[3].fn(3)).toBeCloseTo(6, 5) // d/dx(x^2) at 3 = 6
  expect(sys.rows[4].fn(Math.PI / 2)).toBeCloseTo(2, 12) // 2*sin(pi/2)
  expect(sys.rows[5].fn(1)).toBeCloseTo(Math.PI / 2, 12) // asin(1)
  expect(sys.rows[6].getValue()).toBeCloseTo(2, 9) // integral of sin(x) from 0 to pi = 2
  expect(sys.rows[7].fn(-3)).toBe(3)
  expect(sys.rows[7].fn(3)).toBe(9)
})

it('classifies 2D polar, parametric, implicit, inequalities, and 3D implicit/vectors', () => {
  const s2 = compileSystem(
    ['r = 2 + cos(3θ)', '(cos(t), sin(t))', 'x^2 + y^2 = 9', 'y <= 2x + 1', '(1, 2)'],
    { mode: 'scientific' },
  )
  expect(s2.rows.map((r) => r.kind)).toEqual(['polar', 'parametric2d', 'implicit2d', 'inequality2d', 'point2d'])
  expect(s2.rows[2].fnXY(3, 0)).toBeCloseTo(0, 12)
  expect(s2.rows[3].fnXY(0, 0)).toBeCloseTo(-1, 12)

  const s3 = compileSystem(['x^2 + y^2 + z^2 = 4', 'vec(1, 2, 3)'], { mode: '3d' })
  expect(s3.rows.map((r) => r.kind)).toEqual(['implicit3d', 'vector3d'])
  expect(s3.rows[0].fnXYZ(2, 0, 0)).toBeCloseTo(0, 12)
  expect(s3.rows[1].evalPoint()).toEqual([1, 2, 3])
  expect(formatMathPreview('z = x^2/a^2 - y^2/b^2 {0 <= theta <= 2*pi}')).toContain('≤ θ ≤ 2·π')
})
