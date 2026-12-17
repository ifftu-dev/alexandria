// The Normal and Scientific screens, driven the way the host and a learner
// drive them: the page's own markup, an `init` from a fake `window.alex`, and
// clicks and typing on the DOM. The chart is a recording stand-in, so the
// tests see exactly which curves would be drawn.

import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mountScreen } from './screen.js'

const html = readFileSync(join(import.meta.dirname, 'index.html'), 'utf8')

function fakeChart() {
  const chart = {
    options: null,
    curves: [],
    draws: 0,
    resets: 0,
    view: { xMin: -10, xMax: 10, yMin: -2, yMax: 2 },
    setCurves(next) {
      chart.curves = [...next]
      chart.draws++
    },
    setView(view) {
      chart.view = { ...view }
    },
    reset() {
      chart.resets++
    },
    redraw() {},
    destroy() {},
  }
  return chart
}

function fakeChart3D(options) {
  const chart3d = {
    options,
    items: [],
    targetPoints: [],
    bounds: options?.bounds ?? null,
    camera: null,
    ortho: false,
    visuals: {},
    resets: 0,
    destroyed: false,
    setItems(nextItems, pts) {
      chart3d.items = [...(nextItems ?? [])]
      chart3d.targetPoints = [...(pts ?? [])]
    },
    setBounds(b) {
      chart3d.bounds = { ...b }
    },
    setCamera(preset) {
      chart3d.camera = preset
    },
    setOrtho(v) {
      chart3d.ortho = v
    },
    setVisuals(v) {
      chart3d.visuals = { ...chart3d.visuals, ...v }
    },
    reset() {
      chart3d.resets++
    },
    exportPng() {
      return 'data:image/png;base64,3d'
    },
    destroy() {
      chart3d.destroyed = true
    },
  }
  return chart3d
}

let screen

function mount({ content = {}, state = null, mode = 'learn' } = {}) {
  document.documentElement.innerHTML = html
  let onHost = null
  const alex = {
    onHost: (fn) => {
      onHost = fn
    },
    ready: vi.fn(async () => null),
    persistState: vi.fn(async () => null),
    submit: vi.fn(async () => ({ score: 1 })),
    complete: vi.fn(async () => null),
  }
  const charts = []
  const charts3d = []
  screen = mountScreen(document, {
    alex,
    createChart: (canvas, options) => {
      const chart = fakeChart()
      chart.options = options
      charts.push(chart)
      return chart
    },
    createChart3D: (container, options) => {
      const c3 = fakeChart3D(options)
      charts3d.push(c3)
      return c3
    },
  })
  onHost({ type: 'init', payload: { content, state, mode, granted_capabilities: [] } })
  const chart = () => charts.at(-1)
  const chart3d = () => charts3d.at(-1)
  return { alex, chart, charts, chart3d, charts3d }
}

const $ = (selector) => document.querySelector(selector)
const $$ = (selector) => [...document.querySelectorAll(selector)]
const visible = (el) => {
  for (let node = el; node; node = node.parentElement) if (node.hidden) return false
  return true
}
const rows = () => $$('.fx').filter(visible)
const inputs = () => rows().map((row) => row.querySelector('input'))
const key = (label) => $$('#keys button').find((b) => b.textContent === label && visible(b))
const tab = (name) => $(`#modes [data-mode="${name}"]`)
const click = (el) => el.dispatchEvent(new MouseEvent('click', { bubbles: true }))
function type(input, value) {
  input.value = value
  input.setSelectionRange(value.length, value.length)
  input.dispatchEvent(new Event('input', { bubbles: true }))
}

afterEach(() => {
  screen?.destroy()
  screen = null
})

describe('mode switch', () => {
  it('starts in Normal with one function and the calculator keys', () => {
    mount()
    expect(tab('normal').getAttribute('aria-selected')).toBe('true')
    expect(rows()).toHaveLength(1)
    expect(key('sin')).toBeTruthy()
    expect(key('xʸ')).toBeTruthy()
    expect(key('sin⁻¹')).toBeFalsy()
    expect(visible($('#add'))).toBe(false)
  })

  it('switches to Scientific with more keys, Add function and the options', () => {
    mount()
    click(tab('scientific'))
    expect(tab('scientific').getAttribute('aria-selected')).toBe('true')
    expect(key('sin⁻¹')).toBeTruthy()
    expect(key('|x|')).toBeTruthy()
    expect(visible($('#add'))).toBe(true)
    expect(visible($('#options'))).toBe(true)
  })
})

describe('Scientific functions', () => {
  it('adds more than four expressions in Scientific mode, each drawn in its own slot', () => {
    const { chart } = mount({ state: { mode: 'scientific' } })
    click($('#add'))
    expect(rows()).toHaveLength(2)
    expect(document.activeElement).toBe(inputs()[1])
    type(inputs()[1], 'x')
    expect(chart().curves).toHaveLength(2)
    expect(chart().curves[1](5)).toBe(5)
    click($('#add'))
    click($('#add'))
    click($('#add'))
    expect(rows()).toHaveLength(5)
    expect(visible($('#add'))).toBe(true)
  })

  it('removes a function, and Normal draws only the first', () => {
    const { chart } = mount({ content: { functions: ['1', '2', '3'] }, state: { mode: 'scientific' } })
    click(rows()[1].querySelector('.remove'))
    expect(inputs().map((i) => i.value)).toEqual(['1', '3'])
    expect(chart().curves.map((f) => f(0))).toEqual([1, 3])
    click(tab('normal'))
    expect(chart().curves).toHaveLength(1)
    expect(rows()[0].querySelector('.remove')).toBeNull()
  })
})

describe('chart options', () => {
  const chip = (text) => $$('.chip').find((c) => c.textContent === text)

  it('switches trig to degrees and remembers it', () => {
    const { chart, alex } = mount({ content: { functions: ['sin(x)'] }, state: { mode: 'scientific' } })
    click(chip('Degrees'))
    expect(chip('Degrees').getAttribute('aria-pressed')).toBe('true')
    expect(chart().curves[0](90)).toBeCloseTo(1)
    expect(alex.persistState).toHaveBeenLastCalledWith({ mode: 'scientific', angle: 'deg' })
    expect($('#status').textContent).toContain('DEG')
  })

  it("starts with the author's angle unit and axis ranges", () => {
    const { chart } = mount({ content: { angle: 'deg', x_min: -360, x_max: 360, y_min: -2, y_max: 2 } })
    expect(chart().options.view).toEqual({ xMin: -360, xMax: 360, yMin: -2, yMax: 2 })
    expect(chart().curves[0](90)).toBeCloseTo(1)
  })

  it('frames the chart across the x range when the author set only that', () => {
    const { chart } = mount({ content: { x_min: 0, x_max: 5 } })
    expect(chart().options.view).toBeUndefined()
    expect(chart().options.xRange).toEqual({ xMin: 0, xMax: 5 })
  })

  it('shows the default x range beside a y range the author set alone', () => {
    const { chart } = mount({ content: { y_min: -1, y_max: 1 } })
    expect(chart().options.view).toEqual({ xMin: -10, xMax: 10, yMin: -1, yMax: 1 })
  })

  it('ignores a range that is not finite and ordered', () => {
    const { chart } = mount({ content: { x_min: 5, x_max: 0, y_min: 'a', y_max: 1 } })
    expect(chart().options.view).toBeUndefined()
    expect(chart().options.xRange).toBeUndefined()
  })

  it('lets the learner type axis ranges', () => {
    const { chart } = mount({ state: { mode: 'scientific' } })
    click(chip('Axis ranges'))
    expect(visible($('#ranges'))).toBe(true)
    expect($('[data-range="xMin"]').value).toBe('-10')
    const xMax = $('[data-range="xMax"]')
    xMax.value = '20'
    xMax.dispatchEvent(new Event('change', { bubbles: true }))
    expect(chart().view).toEqual({ xMin: -10, xMax: 20, yMin: -2, yMax: 2 })
    xMax.value = '-50'
    xMax.dispatchEvent(new Event('change', { bubbles: true }))
    expect(chart().view.xMax).toBe(20)
    expect(xMax.getAttribute('aria-invalid')).toBe('true')
  })

  it('tabulates every function across the view and keeps up with typing', () => {
    mount({ content: { functions: ['x', 'ln(x)'] }, state: { mode: 'scientific' } })
    click(chip('Table'))
    const table = () => $$('#values tr').map((tr) => [...tr.children].map((c) => c.textContent))
    expect(table()[0]).toEqual(['x', 'y₁', 'y₂'])
    expect(table()).toContainEqual(['−5', '−5', '—'])
    expect(table()).toContainEqual(['5', '5', '1.609'])
    type(inputs()[0], 'x^2')
    expect(table()).toContainEqual(['5', '25', '1.609'])
  })

  it('reads a tapped point out in the status line', () => {
    const { chart } = mount({ content: { functions: ['sin(x)', 'x'] }, state: { mode: 'scientific' } })
    chart().options.onPoint({ index: 0, x: 2.2, y: Math.sin(2.2) })
    expect($('#status').textContent).toBe('RAD · x = 2.2 · y₁ = 0.808')
    click(tab('normal'))
    chart().options.onPoint({ index: 0, x: 1.5708, y: 1 })
    expect($('#status').textContent).toBe('x = 1.571 · y = 1')
    chart().options.onPoint(null)
    expect($('#status').textContent).toBe('')
  })

  it('returns the chart to its default view with Reset', () => {
    const { chart } = mount()
    click($('#reset'))
    expect(chart().resets).toBe(1)
  })
})

describe('match-the-graph challenge', () => {
  const challenge = { target: 'x^2 - 1' }

  it('draws the target beside one empty function, in either mode', () => {
    const { chart } = mount({ content: challenge, state: { mode: 'scientific' } })
    expect(visible($('#task'))).toBe(true)
    expect(inputs().map((i) => i.value)).toEqual([''])
    expect(visible($('#add'))).toBe(false)
    expect(chart().curves[0]).toBeNull()
    expect(chart().curves[3](3)).toBe(8)
    type(inputs()[0], 'x')
    expect(chart().curves[0](3)).toBe(3)
    expect(chart().curves[3](3)).toBe(8)
  })

  it("submits the learner's function and says whether it matches", async () => {
    const { alex } = mount({ content: { ...challenge, angle: 'deg' } })
    type(inputs()[0], 'x^2-1')
    click($('#submit'))
    await vi.waitFor(() => expect($('#result').textContent).toBe('It matches the target graph.'))
    // The grader reads the angle unit from the lesson, so the learner sends only the function.
    expect(alex.submit).toHaveBeenCalledWith({ expression: 'x^2-1' }, { activity: 'match_graph' })
    alex.submit.mockResolvedValueOnce({ score: 0 })
    type(inputs()[0], 'x^2')
    click($('#submit'))
    await vi.waitFor(() => expect($('#result').textContent).toBe('Not yet. Compare your graph with the target.'))
  })

  it('asks for a whole function before submitting', () => {
    const { alex } = mount({ content: challenge })
    type(inputs()[0], 'x^')
    click($('#submit'))
    expect($('#result').textContent).toBe('Finish your function first.')
    expect(alex.submit).not.toHaveBeenCalled()
  })

  it('has no Check button in an explorer', () => {
    mount()
    expect(visible($('#submit'))).toBe(false)
    expect(visible($('#task'))).toBe(false)
  })
})

describe('remembered mode', () => {
  it("saves the learner's mode through host storage", () => {
    const { alex } = mount()
    click(tab('scientific'))
    expect(alex.persistState).toHaveBeenLastCalledWith(expect.objectContaining({ mode: 'scientific' }))
  })

  it('opens in the mode the learner used last', () => {
    mount({ state: { mode: 'scientific' } })
    expect(tab('scientific').getAttribute('aria-selected')).toBe('true')
    expect(key('sin⁻¹')).toBeTruthy()
  })

  it('saves nothing while the author previews the activity', () => {
    const { alex } = mount({ mode: 'author' })
    click(tab('scientific'))
    expect(alex.persistState).not.toHaveBeenCalled()
  })
})

describe('mode lock', () => {
  it("keeps Normal when the author locks it, whatever was saved", () => {
    mount({ content: { mode_lock: 'normal' }, state: { mode: 'scientific' } })
    expect(tab('normal').getAttribute('aria-selected')).toBe('true')
    expect(visible($('#modes'))).toBe(false)
    expect(key('sin⁻¹')).toBeFalsy()
  })
})

describe('live redraw', () => {
  it('plots a starting function when the author gave none', () => {
    const { chart } = mount()
    expect(inputs()[0].value).toBe('sin(x)')
    expect(chart().curves[0](Math.PI / 2)).toBeCloseTo(1)
  })

  it('redraws on every keystroke, with no Plot key', () => {
    const { chart } = mount()
    const before = chart().draws
    type(inputs()[0], '2x')
    expect(chart().draws).toBe(before + 1)
    expect(chart().curves[0](3)).toBe(6)
    type(inputs()[0], '2x+1')
    expect(chart().curves[0](3)).toBe(7)
    expect(key('Plot')).toBeFalsy()
  })
})

describe('incomplete expressions', () => {
  const message = () => rows()[0].parentElement.querySelector('.err')

  it('keeps the last good graph and says what is missing', () => {
    const { chart } = mount()
    type(inputs()[0], '2x')
    type(inputs()[0], '2x+')
    expect(chart().curves[0](3)).toBe(6)
    expect(visible(message())).toBe(true)
    expect(message().textContent).toBe('A number or x after +')
    expect(inputs()[0].getAttribute('aria-invalid')).toBe('true')
  })

  it('clears the message once the expression is whole again', () => {
    const { chart } = mount()
    type(inputs()[0], 'sin(x')
    expect(message().textContent).toBe('Close the bracket')
    type(inputs()[0], 'sin(x)+1')
    expect(visible(message())).toBe(false)
    expect(chart().curves[0](0)).toBe(1)
  })

  it('removes the curve, without a message, when the field is emptied', () => {
    const { chart } = mount()
    type(inputs()[0], '')
    expect(chart().curves[0]).toBeNull()
    expect(visible(message())).toBe(false)
  })
})

describe('keypad', () => {
  function caret(input, start, end = start) {
    input.focus()
    input.setSelectionRange(start, end)
  }

  it('inserts at the cursor and redraws', () => {
    const { chart } = mount()
    const input = inputs()[0]
    type(input, 'x+1')
    caret(input, 1)
    click(key('×'))
    click(key('2'))
    expect(input.value).toBe('x×2+1')
    expect(input.selectionStart).toBe(3)
    expect(chart().curves[0](3)).toBe(7)
    caret(input, 0)
    click(key('sin'))
    expect(input.value).toBe('sin(x×2+1')
    expect(input.selectionStart).toBe(4)
    expect(visible(rows()[0].parentElement.querySelector('.err'))).toBe(true)
    caret(input, input.value.length)
    click(key(')'))
    expect(chart().curves[0](0)).toBeCloseTo(Math.sin(1))
  })

  it('replaces a selection', () => {
    mount()
    const input = inputs()[0]
    type(input, 'sin(x)')
    caret(input, 4, 5)
    click(key('π'))
    expect(input.value).toBe('sin(π)')
  })

  it('has keys for powers and the absolute value', () => {
    mount()
    const input = inputs()[0]
    type(input, 'x')
    click(key('xʸ'))
    expect(input.value).toBe('x^')
    click(tab('scientific'))
    const sci = inputs()[0]
    type(sci, '')
    click(key('|x|'))
    expect(sci.value).toBe('abs(')
  })

  it('deletes back a character, or a whole function name, and clears', () => {
    mount()
    const input = inputs()[0]
    type(input, '2sin(')
    click(key('⌫'))
    expect(input.value).toBe('2')
    click(key('⌫'))
    expect(input.value).toBe('')
    type(input, 'x+1')
    click(key('Clear'))
    expect(input.value).toBe('')
  })

  it('sends keyboard typing to the function when focus is elsewhere', () => {
    const { chart } = mount()
    const input = inputs()[0]
    type(input, '2')
    input.blur()
    const press = (k) =>
      document.body.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }))
    press('x')
    expect(input.value).toBe('2x')
    expect(document.activeElement).toBe(input)
    press('Backspace')
    expect(input.value).toBe('2')
    expect(chart().curves[0](0)).toBe(2)
    for (const k of ['Shift', 'Tab', 'ArrowLeft']) press(k)
    expect(input.value).toBe('2')
  })

  it('types into the function the learner last chose', () => {
    mount({ content: { functions: ['x', 'x^2'] } })
    click(tab('scientific'))
    const second = inputs()[1]
    caret(second, 3)
    click(key('+'))
    expect(second.value).toBe('x^2+')
    expect(inputs()[0].value).toBe('x')
  })
})

describe('Phase 1 & 2 features: sliders, visibility, undo/redo, 3D, and graded challenges', () => {
  it('auto-creates sliders for free parameters and updates curves live', () => {
    const { chart } = mount({ content: { functions: ['a*x'] }, state: { mode: 'scientific' } })
    expect(visible($('#sliders'))).toBe(true)
    const slider = $('[data-sval="a"]')
    expect(slider).toBeTruthy()
    expect(chart().curves[0](3)).toBe(3)
    slider.value = '4'
    slider.dispatchEvent(new Event('input', { bubbles: true }))
    expect(chart().curves[0](3)).toBe(12)
  })

  it('toggles visibility, supports locked/hidden rows, and undoes/redoes edits', () => {
    const { chart } = mount({
      content: { functions: ['x', '2*x'], locked_rows: [0] },
      state: { mode: 'scientific' },
    })
    expect(inputs()[0].readOnly).toBe(true)
    expect(rows()[0].querySelector('.remove')).toBeNull()
    click(rows()[1].querySelector('.vis-btn'))
    expect(chart().curves[1]).toBeNull()
    click($('#undo'))
    expect(chart().curves[1](3)).toBe(6)
    click($('#redo'))
    expect(chart().curves[1]).toBeNull()
  })

  it('switches to 3D mode, renders surfaces, handles camera presets, and disposes WebGL on exit', async () => {
    const { chart3d } = mount({ content: { functions: ['z = x^2 - y^2'] } })
    click(tab('3d'))
    await vi.waitFor(() => expect(chart3d()).toBeTruthy())
    expect(visible($('#chart3d'))).toBe(true)
    expect(visible($('#chart'))).toBe(false)
    expect(chart3d().items[0].kind).toBe('explicit3d')
    click($('[data-cam="xy"]'))
    expect(chart3d().camera).toBe('xy')
    click($('#toggle-ortho'))
    expect(chart3d().ortho).toBe(true)
    const instance = chart3d()
    click(tab('scientific'))
    expect(instance.destroyed).toBe(true)
  })

  it('submits graded 3D, slider, and target-points challenges', async () => {
    // 3D challenge
    const ch3 = mount({ content: { challenge_type: 'match3d', target: 'z = x^2 - y^2' } })
    expect(tab('3d').getAttribute('aria-selected')).toBe('true')
    type(inputs()[0], 'z = x^2 - y^2')
    click($('#submit'))
    await vi.waitFor(() => expect($('#result').textContent).toBe('It matches the target 3D surface.'))
    expect(ch3.alex.submit).toHaveBeenCalledWith({ expression: 'z = x^2 - y^2' }, { activity: 'match_graph_3d' })
    screen.destroy()

    // Slider challenge
    const chS = mount({
      content: {
        challenge_type: 'sliders',
        template: 'a*sin(x)',
        target: '2*sin(x)',
        sliders: [{ name: 'a', value: 1, min: -5, max: 5, step: 0.5 }],
      },
    })
    const sl = $('[data-sval="a"]')
    sl.value = '2'
    sl.dispatchEvent(new Event('input', { bubbles: true }))
    click($('#submit'))
    await vi.waitFor(() => expect($('#result').textContent).toBe('It matches the target graph.'))
    expect(chS.alex.submit).toHaveBeenCalledWith(
      { expression: 'a*sin(x)', sliders: { a: 2 } },
      { activity: 'match_sliders' },
    )
    screen.destroy()

    // Target-points challenge
    const chP = mount({
      content: {
        challenge_type: 'points',
        target_points: [
          [0, 1],
          [2, 5],
        ],
      },
    })
    type(inputs()[0], '2*x + 1')
    click($('#submit'))
    await vi.waitFor(() =>
      expect($('#result').textContent).toBe('Your graph passes through all target points.'),
    )
    expect(chP.alex.submit).toHaveBeenCalledWith({ expression: '2*x + 1' }, { activity: 'match_points' })
  })
})
