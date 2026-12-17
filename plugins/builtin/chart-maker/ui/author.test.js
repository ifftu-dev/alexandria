// The author editor, driven the way the course composer drives it: the page's
// own markup opened in author mode with the element's saved configuration,
// edits typed into the form, and the `author_config` events the host stages
// as the element's config.

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mountScreen } from './screen.js'
import { readConfig, writeConfig } from './config.js'

const html = readFileSync(join(import.meta.dirname, 'index.html'), 'utf8')

function fakeChart(options) {
  const chart = {
    options,
    curves: [],
    view: { xMin: -10, xMax: 10, yMin: -2, yMax: 2 },
    setCurves(next) {
      chart.curves = [...next]
    },
    setView() {},
    reset() {},
    redraw() {},
    destroy() {},
  }
  return chart
}

let screen

function open(content = {}) {
  document.documentElement.innerHTML = html
  let onHost = null
  const alex = {
    onHost: (fn) => {
      onHost = fn
    },
    ready: vi.fn(async () => null),
    persistState: vi.fn(async () => null),
    submit: vi.fn(async () => null),
    emitEvent: vi.fn(async () => null),
  }
  const charts = []
  screen = mountScreen(document, {
    alex,
    createChart: (canvas, options) => {
      const chart = fakeChart(options)
      charts.push(chart)
      return chart
    },
  })
  onHost({ type: 'init', payload: { content, state: null, mode: 'author', granted_capabilities: [] } })
  const saved = () => alex.emitEvent.mock.calls.filter(([type]) => type === 'author_config').map(([, c]) => c)
  return { alex, chart: () => charts.at(-1), charts, saved }
}

afterEach(() => screen?.destroy())

const $ = (selector) => document.querySelector(selector)
const $$ = (selector) => [...document.querySelectorAll(selector)]
const visible = (el) => {
  for (let node = el; node; node = node.parentElement) if (node.hidden) return false
  return true
}
const fn = (i) => $(`[data-fn="${i}"]`)
const bound = (name) => $(`[data-bound="${name}"]`)
const angle = (value) => $(`input[name="a-angle"][value="${value}"]`)
function type(input, value) {
  input.value = value
  input.dispatchEvent(new Event('input', { bubbles: true }))
}
function check(input, on = true) {
  input.checked = on
  input.dispatchEvent(new Event('change', { bubbles: true }))
}
const errorOf = (input) => input.closest('.field').querySelector('.err')

/** The form's settings as an author reads them back. */
function form() {
  return {
    functions: [0, 1, 2, 3].map((i) => fn(i).value),
    target: $('#a-target').value,
    angle: angle('deg').checked ? 'deg' : 'rad',
    bounds: ['x_min', 'x_max', 'y_min', 'y_max'].map((b) => bound(b).value),
    lock: $('#a-lock').checked,
  }
}

const explorer = {
  functions: ['x^2', 'sin(x)'],
  x_min: -5,
  x_max: 5,
  y_min: -2,
  y_max: 8,
  angle: 'deg',
  mode_lock: 'normal',
}

describe('author editor', () => {
  it('opens in place of the learner controls', () => {
    open()
    expect(visible($('#author'))).toBe(true)
    expect(visible($('#keys'))).toBe(false)
    expect(visible($('#modes'))).toBe(false)
    expect(visible($('#check'))).toBe(false)
  })

  it('fills the form from the saved configuration', () => {
    open(explorer)
    expect(form()).toEqual({
      functions: ['x^2', 'sin(x)', '', ''],
      target: '',
      angle: 'deg',
      bounds: ['-5', '5', '-2', '8'],
      lock: true,
    })
  })

  it("writes every setting into the element's config", () => {
    const { saved } = open()
    type(fn(0), 'x^2 - 1')
    type($('#a-target'), '2sin(x)')
    check(angle('deg'))
    type(bound('x_min'), '-360')
    type(bound('x_max'), '360')
    type(bound('y_min'), '−3')
    type(bound('y_max'), '3')
    check($('#a-lock'))
    expect(saved().at(-1)).toEqual({
      functions: ['x^2 - 1'],
      x_min: -360,
      x_max: 360,
      y_min: -3,
      y_max: 3,
      angle: 'deg',
      mode_lock: 'normal',
      target: '2sin(x)',
    })
  })

  it('round-trips: a saved configuration reopens as the same form and saves unchanged', () => {
    const first = open()
    type(fn(0), 'x')
    type(fn(2), 'cos(x)')
    type(bound('x_min'), '0')
    type(bound('x_max'), '6.5')
    const config = first.saved().at(-1)
    expect(config).toEqual({ functions: ['x', 'cos(x)'], x_min: 0, x_max: 6.5, angle: 'rad' })

    const second = open(config)
    expect(form()).toEqual({
      functions: ['x', 'cos(x)', '', ''],
      target: '',
      angle: 'rad',
      bounds: ['0', '6.5', '', ''],
      lock: false,
    })
    check(angle('rad'))
    expect(second.saved().at(-1)).toEqual(config)
  })

  it('previews the starting functions and the target as the author types', () => {
    const { chart } = open({ functions: ['x', 'x^2'] })
    expect(chart().curves[1](3)).toBe(9)
    type($('#a-target'), 'x + 1')
    // A challenge gives the learner one function, beside the target.
    expect(chart().curves[0](3)).toBe(3)
    expect(chart().curves[1]).toBeNull()
    expect(chart().curves[3](3)).toBe(4)
    expect(visible(fn(1))).toBe(false)
  })

  it('previews the axis ranges', () => {
    const { chart } = open()
    type(bound('x_min'), '-1')
    type(bound('x_max'), '1')
    expect(chart().options.xRange).toEqual({ xMin: -1, xMax: 1 })
    type(bound('y_min'), '0')
    type(bound('y_max'), '2')
    expect(chart().options.view).toEqual({ xMin: -1, xMax: 1, yMin: 0, yMax: 2 })
  })

  it('saves nothing while an expression is incomplete, and says what is missing', () => {
    const { saved } = open()
    type($('#a-target'), 'sin(')
    expect(errorOf($('#a-target')).textContent).toMatch(/bracket/i)
    expect(visible(errorOf($('#a-target')))).toBe(true)
    expect(saved()).toEqual([])
    type($('#a-target'), 'sin(x)')
    expect(visible(errorOf($('#a-target')))).toBe(false)
    expect(saved().at(-1).target).toBe('sin(x)')
  })

  it('needs both ends of a range, smallest first', () => {
    const { saved } = open()
    type(bound('x_min'), '4')
    expect(visible(errorOf(bound('x_min')))).toBe(true)
    expect(saved()).toEqual([])
    type(bound('x_max'), '2')
    expect(saved()).toEqual([])
    type(bound('x_max'), '8')
    expect(visible(errorOf(bound('x_min')))).toBe(false)
    expect(saved().at(-1)).toMatchObject({ x_min: 4, x_max: 8 })
  })
})

describe('stored configuration', () => {
  it('reads back what it writes', () => {
    const challenge = { functions: ['x'], x_min: -5, x_max: 5, angle: 'deg', target: 'sin(x)' }
    expect(writeConfig(readConfig(challenge))).toEqual(challenge)
    expect(writeConfig(readConfig(explorer))).toEqual(explorer)
  })

  it('drops what it cannot use', () => {
    expect(
      readConfig({ functions: ['x', 3, ' ', 'a', 'b', 'c'], x_min: 2, x_max: 1, y_min: 0, z_min: 4, z_max: 2, angle: 'grad', mode_lock: 'yes' }),
    ).toMatchObject({ functions: ['x', 'a', 'b', 'c'], x: null, y: null, z: null, angle: 'rad', modeLock: false, target: '' })
    expect(readConfig(null)).toEqual(readConfig({}))
  })

  it('round-trips 3D, slider, and target-point challenge configurations', () => {
    const ch3d = {
      functions: ['z = x^2 + y^2'],
      x_min: -4,
      x_max: 4,
      y_min: -4,
      y_max: 4,
      z_min: -2,
      z_max: 10,
      angle: 'rad',
      mode: '3d',
      challenge_type: 'match3d',
      target: 'z = x^2/4 - y^2/4',
    }
    expect(writeConfig(readConfig(ch3d))).toEqual(ch3d)

    const chSliders = {
      angle: 'rad',
      challenge_type: 'sliders',
      target: '2*sin(x) + 1',
      template: 'a*sin(x) + b',
      sliders: [{ name: 'a', value: 1, min: -5, max: 5, step: 0.1 }],
      target_sliders: { a: 2, b: 1 },
    }
    expect(writeConfig(readConfig(chSliders))).toEqual(chSliders)

    const chPoints = {
      angle: 'rad',
      challenge_type: 'points',
      target_points: [
        [0, 1],
        [2, 5],
      ],
    }
    expect(writeConfig(readConfig(chPoints))).toEqual(chPoints)
  })

  it('keeps one starting function in a challenge', () => {
    expect(readConfig({ functions: ['x', 'x^2'], target: 'x' }).functions).toEqual(['x'])
  })
})
