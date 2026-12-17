// Chart Maker's Normal, Scientific, and 3D screens.
//
// mountScreen(document, { alex, createChart, createChart3D }) wires the page in
// index.html to the host bridge (`window.alex`), the 2D canvas chart, and a
// lazily-loaded 3D WebGL renderer (chart3d.js).

import { EXTRA_PALETTE, formatTick, ticks, tickStep } from './chart.js'
import { compile, compileSystem, formatMathPreview } from './expr.js'
import { MAX_FUNCTIONS, bounds3dOptions, readConfig, viewOptions } from './config.js'
import { mountAuthor } from './author.js'

const BACK = Symbol('back')
const CLEAR = Symbol('clear')

const NORMAL_KEYS = [
  [
    ['sin', 'sin(', 'fn'],
    ['cos', 'cos(', 'fn'],
    ['tan', 'tan(', 'fn'],
    ['√', '√(', 'fn'],
    ['x', 'x', 'op'],
    ['7', '7'],
    ['8', '8'],
    ['9', '9'],
    ['(', '(', 'mut'],
    [')', ')', 'mut'],
    ['4', '4'],
    ['5', '5'],
    ['6', '6'],
    ['×', '×', 'op'],
    ['÷', '÷', 'op'],
    ['1', '1'],
    ['2', '2'],
    ['3', '3'],
    ['+', '+', 'op'],
    ['−', '−', 'op'],
    ['0', '0'],
    ['.', '.'],
    ['π', 'π', 'fn'],
    ['x²', '^2', 'op'],
    ['⌫', BACK, 'mut'],
  ],
  [
    ['Clear', CLEAR, 'mut'],
    ['xʸ', '^', 'op'],
  ],
]

const SCIENTIFIC_KEYS = [
  [
    ['sin⁻¹', 'asin(', 'fn'],
    ['cos⁻¹', 'acos(', 'fn'],
    ['tan⁻¹', 'atan(', 'fn'],
    ['ln', 'ln(', 'fn'],
    ['log', 'log(', 'fn'],
    ['sin', 'sin(', 'fn'],
    ['cos', 'cos(', 'fn'],
    ['tan', 'tan(', 'fn'],
    ['eˣ', 'e^(', 'fn'],
    ['10ˣ', '10^(', 'fn'],
    ['|x|', 'abs(', 'fn'],
    ['n!', '!', 'fn'],
    ['xʸ', '^', 'op'],
    ['ʸ√x', 'root(', 'fn'],
    ['e', 'e', 'fn'],
    ['y', 'y', 'op'],
    ['r', 'r', 'op'],
    ['θ', 'θ', 'op'],
    ['=', '=', 'op'],
    ['≤', '≤', 'op'],
    ['x', 'x', 'op'],
    ['7', '7'],
    ['8', '8'],
    ['9', '9'],
    ['÷', '÷', 'op'],
    ['(', '(', 'mut'],
    ['4', '4'],
    ['5', '5'],
    ['6', '6'],
    ['×', '×', 'op'],
    [')', ')', 'mut'],
    ['1', '1'],
    ['2', '2'],
    ['3', '3'],
    ['−', '−', 'op'],
    ['π', 'π', 'fn'],
    ['0', '0'],
    ['.', '.'],
    ['⌫', BACK, 'mut'],
    ['+', '+', 'op'],
  ],
  [
    ['Clear', CLEAR, 'mut'],
    ['∫', 'int(', 'fn'],
    ['d/dx', 'deriv(', 'fn'],
    ['{', '{', 'mut'],
    ['}', '}', 'mut'],
  ],
]

const KEYS_3D = [
  [
    ['x', 'x', 'op'],
    ['y', 'y', 'op'],
    ['z', 'z', 'op'],
    ['r', 'r', 'op'],
    ['θ', 'θ', 'op'],
    ['sin', 'sin(', 'fn'],
    ['cos', 'cos(', 'fn'],
    ['√', '√(', 'fn'],
    ['u', 'u', 'op'],
    ['v', 'v', 'op'],
    ['7', '7'],
    ['8', '8'],
    ['9', '9'],
    ['(', '(', 'mut'],
    [')', ')', 'mut'],
    ['4', '4'],
    ['5', '5'],
    ['6', '6'],
    ['×', '×', 'op'],
    ['÷', '÷', 'op'],
    ['1', '1'],
    ['2', '2'],
    ['3', '3'],
    ['+', '+', 'op'],
    ['−', '−', 'op'],
    ['0', '0'],
    ['.', '.'],
    ['π', 'π', 'fn'],
    ['x²', '^2', 'op'],
    ['⌫', BACK, 'mut'],
  ],
  [
    ['Clear', CLEAR, 'mut'],
    ['=', '=', 'op'],
    ['xʸ', '^', 'op'],
    ['≤', '≤', 'op'],
    ['{ }', '{}', 'mut'],
  ],
]

const ROW_COLOR_SWATCHES = [
  null, // theme slot default
  '#4f46e5',
  '#dc2626',
  '#16a34a',
  '#d97706',
  ...EXTRA_PALETTE,
]

const KIND_LABELS = {
  explicit: '',
  polar: 'polar',
  parametric2d: 'param',
  implicit2d: 'implicit',
  inequality2d: 'region',
  inequality_chain: 'region',
  integral: '∫',
  point2d: 'point',
  vector2d: 'vec',
  funcDef: 'fn',
  slider: 'slider',
  explicit3d: 'z(x,y)',
  cylindrical: 'cyl',
  implicit3d: 'F=0',
  parametric3d: 'surf',
  curve3d: 'curve',
  point3d: 'pt 3D',
  vector3d: 'vec 3D',
}

/**
 * The text and cursor after pressing a key with [start, end) selected.
 * BACK deletes the selection, or the character (or whole `name(`) before the
 * cursor; CLEAR empties the field.
 */
export function press(value, start, end, insert) {
  if (insert === CLEAR) return { value: '', cursor: 0 }
  if (insert === BACK) {
    if (start === end) start = Math.max(0, start - (value.slice(0, start).match(/[a-z]+\($/i)?.[0].length ?? 1))
    return { value: value.slice(0, start) + value.slice(end), cursor: start }
  }
  return { value: value.slice(0, start) + insert + value.slice(end), cursor: start + insert.length }
}

const SUBSCRIPTS = ['₁', '₂', '₃', '₄', '₅', '₆', '₇', '₈', '₉']
const subOf = (i) => (i < SUBSCRIPTS.length ? SUBSCRIPTS[i] : String(i + 1))

/** f(x), or NaN where it throws. */
function evaluateAt(fn, x) {
  try {
    return fn(x)
  } catch {
    return NaN
  }
}

const formatValue = (value) => (Number.isFinite(value) ? formatTick(value, 0.001) : '—')
const formatBound = (value) => String(Number(value.toPrecision(4)))

/** Whether a string uses rich multi-var/equation/calculus syntax beyond simple 1D y = f(x). */
function needsRichEngine(source) {
  if (!source) return false
  return /[=,<>:{}\[\]θ']|\b(y|z|r|t|u|v|theta|int|deriv|tangent|sinh|cosh|tanh|floor|ceil|round|sign|min|max|mod|atan2)\b|[a-zA-Z]\s*\(/i.test(
    source,
  ) && !/^\s*(?:sin|cos|tan|asin|acos|atan|sqrt|abs|ln|log|exp|root)\s*\(/i.test(source.trim())
}

export function mountScreen(doc, { alex, createChart, createChart3D = null }) {
  const el = (id) => doc.getElementById(id)
  const app = el('app')
  let mode = 'normal'
  let chart = null
  let chart3d = null
  let chart3dFactory = createChart3D
  let chart3dLoading = null
  let bounds3d = { xMin: -5, xMax: 5, yMin: -5, yMax: 5, zMin: -5, zMax: 5 }
  let ortho3d = false
  let grid3d = true
  let contours3d = false
  let sliceEnabled = false
  let sliceZ = 0

  let initialConfig = readConfig({})
  let functions = ['sin(x)']
  let hiddenRowSet = new Set()
  let rowColors = new Map()
  let lockedRowSet = new Set()
  let hiddenHelperSet = new Set()
  let sliderValues = {}
  let sliderBounds = {}
  let activeSystem = null
  let angle = 'rad'
  let lastGood = []
  let active = 0
  let locked = false
  let lockedMode = null
  let saving = false
  let dirtyWorkspace = false
  let point = null
  let curves = []
  let showKeyPoints = true

  // Challenge state
  let challengeType = null // 'match' | 'match3d' | 'sliders' | 'points' | null
  let target = null // { source, fn, item }
  let targetPoints = []
  let authorAngle = 'rad'
  let submitting = false
  let author = null

  // Undo / redo history
  let undoStack = []
  let redoStack = []
  let lastSnapshot = ''

  // Slider animation state
  const playingSliders = new Map() // name -> { dir: 1 | -1 }
  let animRaf = 0
  let animLastTime = 0

  const keyActions = new WeakMap()

  const isChallenge = () => Boolean(challengeType)
  const isSingleEditableChallenge = () =>
    (challengeType === 'match' || challengeType === 'match3d' || challengeType === 'points') &&
    lockedRowSet.size === 0 &&
    hiddenHelperSet.size === 0
  const shownCount = () => (mode === 'normal' ? 1 : functions.length)
  const maxFunctions = () => (isSingleEditableChallenge() ? 1 : MAX_FUNCTIONS)
  const nameOf = (index) => (mode === 'normal' ? 'y' : mode === '3d' ? `e${subOf(index)}` : `y${subOf(index)}`)

  function snapshotState() {
    return JSON.stringify({
      functions,
      sliderValues,
      hidden: [...hiddenRowSet].sort((a, b) => a - b),
      colors: [...rowColors.entries()],
    })
  }

  function pushHistory() {
    const snap = snapshotState()
    if (snap === lastSnapshot) return
    if (lastSnapshot) undoStack.push(lastSnapshot)
    if (undoStack.length > 60) undoStack.shift()
    redoStack = []
    lastSnapshot = snap
    updateHistoryButtons()
  }

  function restoreSnapshot(snap) {
    try {
      const parsed = JSON.parse(snap)
      functions = Array.isArray(parsed.functions) && parsed.functions.length ? parsed.functions : ['']
      sliderValues = parsed.sliderValues && typeof parsed.sliderValues === 'object' ? { ...parsed.sliderValues } : {}
      hiddenRowSet = new Set(Array.isArray(parsed.hidden) ? parsed.hidden : [])
      rowColors = new Map(Array.isArray(parsed.colors) ? parsed.colors : [])
      lastSnapshot = snap
      dirtyWorkspace = true
      renderRows()
      plot()
      save()
      updateHistoryButtons()
    } catch {
      // ignore corrupted snapshot
    }
  }

  function updateHistoryButtons() {
    const u = el('undo')
    const r = el('redo')
    if (u) u.disabled = undoStack.length === 0
    if (r) r.disabled = redoStack.length === 0
  }

  function stopAllAnimations() {
    playingSliders.clear()
    if (animRaf && typeof cancelAnimationFrame === 'function') cancelAnimationFrame(animRaf)
    animRaf = 0
    animLastTime = 0
  }

  function tickAnimations(now) {
    if (!playingSliders.size) {
      animRaf = 0
      animLastTime = 0
      return
    }
    const dt = animLastTime ? Math.min(0.08, (now - animLastTime) / 1000) : 0.016
    animLastTime = now
    for (const [name, st] of playingSliders) {
      const b = sliderBounds[name] ?? { min: -10, max: 10, step: 0.05 }
      const span = Math.max(0.001, b.max - b.min)
      let val = (sliderValues[name] ?? 1) + st.dir * (span / 6) * dt
      if (val >= b.max) {
        val = b.max
        st.dir = -1
      } else if (val <= b.min) {
        val = b.min
        st.dir = 1
      }
      sliderValues[name] = Number(val.toFixed(3))
      activeSystem?.setSlider(name, sliderValues[name])
      const card = el('sliders')?.querySelector(`[data-slider="${name}"]`)
      if (card) {
        const range = card.querySelector('input[type="range"]')
        const out = card.querySelector('.slider-val')
        if (range) range.value = String(sliderValues[name])
        if (out) out.textContent = formatValue(sliderValues[name])
      }
    }
    redrawCompiled(true)
    if (typeof requestAnimationFrame === 'function') animRaf = requestAnimationFrame(tickAnimations)
  }

  async function ensureChart3D() {
    if (chart3d) return chart3d
    if (!chart3dFactory) {
      chart3dLoading ??= import('./chart3d.js').then((m) => m.createChart3D)
      chart3dFactory = await chart3dLoading
    }
    if (mode !== '3d' && !author) return null
    chart3d = chart3dFactory(el('chart3d'), { bounds: bounds3d })
    chart3d.setOrtho?.(ortho3d)
    chart3d.setVisuals?.({ grid: grid3d, contours: contours3d, slice: sliceEnabled ? sliceZ : null })
    return chart3d
  }

  function destroyChart3D() {
    if (chart3d) {
      chart3d.destroy()
      chart3d = null
    }
  }

  function compileTargetItem() {
    if (!target?.source) return null
    const targetMode = challengeType === 'match3d' || mode === '3d' ? '3d' : 'scientific'
    const res = compileSystem([target.source], { angle, mode: targetMode, sliderValues })
    const row = res.rows[0]
    if (!row?.ok) {
      const basic = compile(target.source, { angle })
      return basic.ok ? { kind: 'explicit', fn: basic.fn, colorIndex: 3, dashed: true, isTarget: true } : null
    }
    return { ...row, colorIndex: 3, dashed: true, opacity: targetMode === '3d' ? 0.45 : 1, isTarget: true }
  }

  function renderSliders(sliders) {
    const container = el('sliders')
    if (!container) return
    if (mode === 'normal' || !sliders.length) {
      container.hidden = true
      container.replaceChildren()
      stopAllAnimations()
      return
    }
    container.hidden = false
    container.replaceChildren(
      ...sliders.map((s) => {
        const b = sliderBounds[s.name] ?? { min: s.min, max: s.max, step: s.step }
        sliderBounds[s.name] = b
        const val = sliderValues[s.name] ?? s.value
        sliderValues[s.name] = val
        const playing = playingSliders.has(s.name)
        const playBtn = make(
          'button',
          {
            type: 'button',
            class: 'slider-play',
            'data-play': s.name,
            'aria-pressed': String(playing),
            'aria-label': `${playing ? 'Pause' : 'Play'} ${s.name}`,
          },
          playing ? '⏸' : '▶',
        )
        const valOut = make('span', { class: 'slider-val' }, formatValue(val))
        const head = make('div', { class: 'slider-head' }, make('span', {}, `${s.name} = `, valOut), playBtn)
        const minIn = make('input', {
          type: 'text',
          inputMode: 'decimal',
          class: 'slider-bound',
          'data-smin': s.name,
          'aria-label': `${s.name} min`,
          value: String(b.min),
        })
        const range = make('input', {
          type: 'range',
          min: String(b.min),
          max: String(b.max),
          step: String(b.step),
          value: String(val),
          'data-sval': s.name,
          'aria-label': `Slider ${s.name}`,
        })
        const maxIn = make('input', {
          type: 'text',
          inputMode: 'decimal',
          class: 'slider-bound',
          'data-smax': s.name,
          'aria-label': `${s.name} max`,
          value: String(b.max),
        })
        const track = make('div', { class: 'slider-track' }, minIn, range, maxIn)
        return make('div', { class: 'slider-card', 'data-slider': s.name }, head, track)
      }),
    )
  }

  let compiledRichItems = []
  let compiledTargetItem = null

  function redrawCompiled(dragging = false) {
    if (mode === '3d') {
      const items3d = compiledRichItems.filter((it) => it && !it.hidden)
      if (compiledTargetItem) items3d.push(compiledTargetItem)
      const pts3d = targetPoints.filter((p) => p.length === 3)
      if (chart3d) {
        chart3d.setItems(items3d, pts3d, { dragging })
      } else {
        ensureChart3D().then((c) => {
          if (c && mode === '3d') c.setItems(items3d, pts3d, { dragging: false })
        })
      }
      renderTable()
      return
    }

    if (!chart) return
    const pts2d = targetPoints.filter((p) => p.length === 2)
    const canUseRich =
      typeof chart.setItems === 'function' &&
      (mode === 'scientific' || pts2d.length > 0 || compiledRichItems.some((it) => it && it.kind !== 'explicit'))

    if (canUseRich) {
      const all = [...compiledRichItems]
      if (compiledTargetItem) all.push(compiledTargetItem)
      chart.setItems(all, pts2d)
    } else {
      const targetFn = compiledTargetItem?.fn ?? target?.fn ?? null
      chart.setCurves(targetFn ? [curves[0] ?? null, null, null, targetFn] : curves)
    }
    renderTable()
  }

  function plot() {
    const count = shownCount()
    const visibleSources = functions.slice(0, count)

    if (mode === 'normal' && !visibleSources.some(needsRichEngine) && !targetPoints.length && challengeType !== 'sliders') {
      // Fast, exact legacy 1D path (preserves 100% of Normal mode error messages and behavior)
      activeSystem = null
      renderSliders([])
      curves = visibleSources.map((source, index) => {
        const line = el('rows').children[index]
        let problem = ''
        let fn = null
        if (source.trim()) {
          const result = compile(source, { angle })
          if (result.ok) {
            lastGood[index] = source
            fn = result.fn
          } else {
            problem = result.error.message
            const previous = lastGood[index] && compile(lastGood[index], { angle })
            if (previous?.ok) fn = previous.fn
          }
        } else lastGood[index] = ''
        if (line) showProblem(line, problem, source, '')
        return fn
      })
      compiledRichItems = curves.map((fn, index) =>
        fn ? { kind: 'explicit', fn, colorIndex: index, color: rowColors.get(index) ?? null, hidden: hiddenRowSet.has(index) } : null,
      )
      compiledTargetItem = target?.source ? compileTargetItem() : null
      if (target?.source && !target.fn) {
        const c = compile(target.source, { angle })
        if (c.ok) target.fn = c.fn
      }
      redrawCompiled(false)
      el('result').textContent = ''
      return
    }

    // Rich 2D Scientific or 3D system compilation (shared scope, named fns, sliders, calculus, 3D)
    const system = compileSystem(visibleSources, {
      angle,
      mode: mode === '3d' ? '3d' : 'scientific',
      sliderValues,
    })
    activeSystem = system

    // Also include sliders defined by a target/template if any
    if (challengeType === 'sliders' && initialConfig.sliders.length) {
      for (const s of initialConfig.sliders) {
        if (!sliderBounds[s.name]) sliderBounds[s.name] = { min: s.min, max: s.max, step: s.step }
        if (sliderValues[s.name] === undefined) sliderValues[s.name] = s.value
      }
    }
    renderSliders(system.sliders)

    const domRows = [...el('rows').children]
    const rowByDataIdx = new Map()
    for (const r of domRows) rowByDataIdx.set(Number(r.dataset.index), r)

    curves = []
    compiledRichItems = system.rows.map((row, index) => {
      const source = visibleSources[index] ?? ''
      const line = rowByDataIdx.get(index)
      const isHiddenHelper = hiddenHelperSet.has(index)
      const isHidden = isHiddenHelper || hiddenRowSet.has(index)

      if (!source.trim()) {
        lastGood[index] = ''
        if (line) showProblem(line, '', '', '')
        curves[index] = null
        return null
      }

      if (row.ok) {
        lastGood[index] = source
        const kindTag = KIND_LABELS[row.kind] ?? ''
        const extraInfo =
          row.kind === 'integral' && typeof row.getValue === 'function'
            ? `= ${formatValue(row.getValue())}`
            : kindTag
        if (line) showProblem(line, '', source, extraInfo)
        curves[index] = !isHidden && typeof row.fn === 'function' && row.kind === 'explicit' ? row.fn : null
        if (row.kind === 'funcDef' || row.kind === 'slider') return null
        return {
          ...row,
          colorIndex: index,
          color: rowColors.get(index) ?? null,
          hidden: isHidden,
        }
      }

      // Error: prefer 1D friendly message if expression does not look rich
      let errMsg = row.error?.message ?? 'Invalid expression'
      if (mode !== '3d' && !needsRichEngine(source)) {
        const basic = compile(source, { angle })
        if (!basic.ok) errMsg = basic.error.message
      }
      if (line) showProblem(line, errMsg, source, '')

      // Keep last good graph while editing
      if (lastGood[index]) {
        const prev = compileSystem([lastGood[index]], {
          angle,
          mode: mode === '3d' ? '3d' : 'scientific',
          sliderValues,
        }).rows[0]
        if (prev?.ok) {
          curves[index] = !isHidden && typeof prev.fn === 'function' && prev.kind === 'explicit' ? prev.fn : null
          return { ...prev, colorIndex: index, color: rowColors.get(index) ?? null, hidden: isHidden }
        }
      }
      curves[index] = null
      return null
    })

    compiledTargetItem = target?.source ? compileTargetItem() : null
    redrawCompiled(false)
    el('result').textContent = ''
  }

  function renderTable() {
    const table = el('values')
    if (!table || table.hidden || !chart || mode === '3d') return
    const { xMin, xMax } = chart.view
    const step = tickStep(xMax - xMin, 6)
    const cell = (tag, text) => make(tag, {}, text)
    table.replaceChildren(
      make('tr', {}, cell('th', 'x'), ...curves.map((_, index) => cell('th', nameOf(index)))),
      ...ticks(xMin, xMax, 6).map((x) =>
        make(
          'tr',
          {},
          cell('td', formatTick(x, step)),
          ...curves.map((fn) => cell('td', fn ? formatValue(evaluateAt(fn, x)) : '')),
        ),
      ),
    )
  }

  function showProblem(line, problem, source = '', kindText = '') {
    const message = line.querySelector('.err')
    if (message) {
      message.textContent = problem && problem[0].toUpperCase() + problem.slice(1)
      message.hidden = !problem
    }
    const input = line.querySelector('input')
    if (input) input.setAttribute('aria-invalid', String(Boolean(problem)))
    const preview = line.querySelector('.math-preview')
    if (preview) {
      const formatted = formatMathPreview(source)
      preview.textContent = formatted !== source.trim() ? formatted : ''
    }
    const kind = line.querySelector('.row-kind')
    if (kind) kind.textContent = kindText
  }

  function make(tag, props = {}, ...children) {
    const node = doc.createElement(tag)
    for (const [name, value] of Object.entries(props)) {
      if (name === 'class') node.className = value
      else if (name.startsWith('data-') || name.startsWith('aria-')) node.setAttribute(name, value)
      else node[name] = value
    }
    node.append(...children)
    return node
  }

  function renderKeys() {
    const layout = mode === '3d' ? KEYS_3D : mode === 'scientific' ? SCIENTIFIC_KEYS : NORMAL_KEYS
    el('keys').replaceChildren(
      ...layout.map((group) =>
        make(
          'div',
          { class: `pad cols-${group.length < 5 ? group.length : 5}` },
          ...group.map(([label, insert, cls = '']) => {
            const button = make('button', { type: 'button', class: `k ${cls}` }, label)
            keyActions.set(button, insert)
            return button
          }),
        ),
      ),
    )
  }

  const touch = typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches

  function renderRows() {
    const rich = mode !== 'normal'
    const count = shownCount()
    const nodes = []
    for (let index = 0; index < count; index++) {
      if (hiddenHelperSet.has(index)) continue
      const source = functions[index] ?? ''
      const name = nameOf(index)
      const isRowLocked = lockedRowSet.has(index) || (challengeType === 'sliders' && index === 0)
      const isHidden = hiddenRowSet.has(index)
      const customColor = rowColors.get(index)
      const message = make('p', { class: 'err', id: `err-${index}`, hidden: true })
      const input = make('input', {
        value: source,
        type: 'text',
        readOnly: isRowLocked,
        inputMode: touch ? 'none' : 'text',
        spellcheck: false,
        autocomplete: 'off',
        autocapitalize: 'off',
        enterKeyHint: 'done',
        'aria-label': `${name} =`,
        'aria-describedby': message.id,
      })
      const dot = make('span', { class: 'dot', 'aria-hidden': 'true' })
      if (customColor) dot.style.background = customColor
      const swatch = make(
        'button',
        {
          type: 'button',
          class: 'swatch-btn',
          title: 'Cycle colour',
          'aria-label': `Change colour for ${name}`,
        },
        dot,
      )
      const rowChildren = [
        rich ? swatch : dot,
        make('span', { class: 'lbl', 'aria-hidden': 'true' }, mode === '3d' ? '' : `${name} =`),
        input,
      ]
      if (isRowLocked) {
        rowChildren.push(make('span', { class: 'lock-badge', 'aria-label': 'Locked expression' }, 'Locked'))
      }
      if (rich) {
        rowChildren.push(
          make(
            'button',
            {
              type: 'button',
              class: 'vis-btn',
              'aria-pressed': String(!isHidden),
              'aria-label': `${isHidden ? 'Show' : 'Hide'} ${name}`,
              title: isHidden ? 'Show' : 'Hide',
            },
            isHidden ? '○' : '◉',
          ),
        )
        if (!isRowLocked) {
          rowChildren.push(
            make('button', { type: 'button', class: 'remove', 'aria-label': `Remove ${name}` }, '✕'),
          )
        }
      }
      const row = make('div', { class: 'fx' }, ...rowChildren)
      const meta = rich
        ? make('div', { class: 'row-meta' }, make('span', { class: 'math-preview' }), make('span', { class: 'row-kind' }))
        : null
      const line = make(
        'div',
        { class: `line${isHidden ? ' is-hidden' : ''}`, 'data-index': index },
        row,
        ...(meta ? [meta] : []),
        message,
      )
      nodes.push(line)
    }
    el('rows').replaceChildren(...nodes)
    el('add').hidden = !rich || functions.length >= maxFunctions() || challengeType === 'sliders'
  }

  const inputAt = (index) => el('rows').querySelector(`.line[data-index="${index}"] input`)

  function updateViewportVisibility() {
    const is3d = mode === '3d'
    el('chart').hidden = is3d
    if (el('chart3d')) el('chart3d').hidden = !is3d
    if (el('cam3d')) el('cam3d').hidden = !is3d
    for (const zEl of el('ranges')?.querySelectorAll('.range-z') ?? []) zEl.hidden = !is3d
    const tableChip = el('options')?.querySelector('[data-panel="table"]')
    if (tableChip) tableChip.hidden = is3d
    const kpChip = el('toggle-keypoints')
    if (kpChip) kpChip.hidden = is3d
    if (is3d && el('values')) el('values').hidden = true
  }

  function setMode(next) {
    const prev = mode
    mode = next
    app.dataset.mode = mode
    for (const button of el('modes').querySelectorAll('[data-mode]'))
      button.setAttribute('aria-selected', String(button.dataset.mode === mode))
    el('options').hidden = mode === 'normal'
    if (prev === '3d' && mode !== '3d') destroyChart3D()
    updateViewportVisibility()
    renderRows()
    renderKeys()
    renderStatus()
    syncView()
  }

  el('rows').addEventListener('input', (event) => {
    const row = event.target.closest('.line')
    if (!row) return
    const idx = Number(row.dataset.index)
    if (lockedRowSet.has(idx) || (challengeType === 'sliders' && idx === 0)) return
    functions[idx] = event.target.value
    dirtyWorkspace = true
    plot()
    save()
  })

  el('rows').addEventListener('change', (event) => {
    if (event.target.closest('.line input')) pushHistory()
  })

  el('rows').addEventListener('click', (event) => {
    const line = event.target.closest('.line')
    if (!line) return
    const index = Number(line.dataset.index)

    if (event.target.closest('.vis-btn')) {
      if (hiddenRowSet.has(index)) hiddenRowSet.delete(index)
      else hiddenRowSet.add(index)
      dirtyWorkspace = true
      pushHistory()
      renderRows()
      plot()
      save()
      return
    }

    if (event.target.closest('.swatch-btn')) {
      const cur = rowColors.get(index) ?? null
      const pos = ROW_COLOR_SWATCHES.indexOf(cur)
      const next = ROW_COLOR_SWATCHES[(pos + 1) % ROW_COLOR_SWATCHES.length]
      if (next) rowColors.set(index, next)
      else rowColors.delete(index)
      dirtyWorkspace = true
      pushHistory()
      renderRows()
      plot()
      save()
      return
    }

    const button = event.target.closest('.remove')
    if (!button) return
    if (lockedRowSet.has(index)) return
    if (functions.length === 1) {
      functions = ['']
      lastGood = []
      hiddenRowSet.clear()
      rowColors.clear()
    } else {
      functions.splice(index, 1)
      lastGood.splice(index, 1)
      // Re-index per-row sets cleanly
      const nextHidden = new Set()
      for (const h of hiddenRowSet) {
        if (h < index) nextHidden.add(h)
        else if (h > index) nextHidden.add(h - 1)
      }
      hiddenRowSet = nextHidden
      const nextColors = new Map()
      for (const [k, v] of rowColors) {
        if (k < index) nextColors.set(k, v)
        else if (k > index) nextColors.set(k - 1, v)
      }
      rowColors = nextColors
    }
    active = Math.min(active, functions.length - 1)
    dirtyWorkspace = true
    pushHistory()
    renderRows()
    plot()
    save()
  })

  el('sliders')?.addEventListener('input', (event) => {
    const range = event.target.closest('input[data-sval]')
    if (!range) return
    const name = range.dataset.sval
    const val = Number(range.value)
    if (!Number.isFinite(val)) return
    sliderValues[name] = val
    dirtyWorkspace = true
    activeSystem?.setSlider(name, val)
    const out = range.closest('.slider-card')?.querySelector('.slider-val')
    if (out) out.textContent = formatValue(val)
    redrawCompiled(true)
  })

  el('sliders')?.addEventListener('change', (event) => {
    const range = event.target.closest('input[data-sval]')
    if (range) {
      redrawCompiled(false)
      pushHistory()
      save()
      return
    }
    const minIn = event.target.closest('input[data-smin]')
    const maxIn = event.target.closest('input[data-smax]')
    if (minIn || maxIn) {
      const name = (minIn ?? maxIn).dataset.smin ?? (minIn ?? maxIn).dataset.smax
      const card = (minIn ?? maxIn).closest('.slider-card')
      const minV = Number(card.querySelector('[data-smin]').value.replace('−', '-'))
      const maxV = Number(card.querySelector('[data-smax]').value.replace('−', '-'))
      if (Number.isFinite(minV) && Number.isFinite(maxV) && minV < maxV) {
        sliderBounds[name] = { ...(sliderBounds[name] ?? { step: 0.05 }), min: minV, max: maxV }
        const r = card.querySelector('input[data-sval]')
        if (r) {
          r.min = String(minV)
          r.max = String(maxV)
        }
      }
    }
  })

  el('sliders')?.addEventListener('click', (event) => {
    const btn = event.target.closest('[data-play]')
    if (!btn) return
    const name = btn.dataset.play
    if (playingSliders.has(name)) {
      playingSliders.delete(name)
      btn.setAttribute('aria-pressed', 'false')
      btn.textContent = '▶'
      redrawCompiled(false)
    } else {
      playingSliders.set(name, { dir: 1 })
      btn.setAttribute('aria-pressed', 'true')
      btn.textContent = '⏸'
      if (!animRaf && typeof requestAnimationFrame === 'function') {
        animRaf = requestAnimationFrame(tickAnimations)
      }
    }
  })

  el('add').addEventListener('click', () => {
    if (functions.length >= maxFunctions()) return
    functions.push('')
    active = functions.length - 1
    dirtyWorkspace = true
    pushHistory()
    renderRows()
    plot()
    inputAt(active)?.focus()
  })

  el('rows').addEventListener('focusin', (event) => {
    const row = event.target.closest('.line')
    if (row) active = Number(row.dataset.index)
  })

  // Keys must not take focus from the field, or the cursor would be lost.
  el('keys').addEventListener('mousedown', (event) => event.preventDefault())
  function pressKey(insert) {
    let index = Math.min(active, shownCount() - 1)
    if (lockedRowSet.has(index) || hiddenHelperSet.has(index)) {
      const editable = functions.findIndex((_, i) => !lockedRowSet.has(i) && !hiddenHelperSet.has(i))
      if (editable < 0) return null
      index = editable
    }
    const input = inputAt(index)
    if (!input || input.readOnly) return null
    const start = input.selectionStart ?? input.value.length
    const end = input.selectionEnd ?? start
    const next = press(input.value, start, end, insert)
    input.value = next.value
    input.setSelectionRange(next.cursor, next.cursor)
    functions[index] = next.value
    dirtyWorkspace = true
    plot()
    save()
    return input
  }

  el('keys').addEventListener('click', (event) => {
    const button = event.target.closest('button')
    if (button && keyActions.has(button)) pressKey(keyActions.get(button))
  })

  // Typing goes to the function even when the chart or a button has focus.
  function onKey(event) {
    if (event.defaultPrevented || event.altKey) return
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'z' && !author) {
      if (event.target.closest?.('input, textarea, select')) return
      event.preventDefault()
      if (event.shiftKey) el('redo')?.click()
      else el('undo')?.click()
      return
    }
    if (event.ctrlKey || event.metaKey) return
    if (event.target.closest?.('input, textarea, select')) return
    const insert = event.key === 'Backspace' ? BACK : event.key.length === 1 && event.key !== ' ' ? event.key : null
    if (insert === null || (!chart && !chart3d) || author) return
    event.preventDefault()
    pressKey(insert)?.focus()
  }
  doc.addEventListener('keydown', onKey)

  function renderStatus() {
    const parts = []
    if (mode === '3d') parts.push('3D')
    if (mode !== 'normal' || angle === 'deg') parts.push(angle === 'deg' ? 'DEG' : 'RAD')
    if (mode !== '3d' && point && point.index < shownCount()) {
      const tag = point.kind ? ` (${point.kind})` : ''
      parts.push(`x = ${formatValue(point.x)}`, `${nameOf(point.index)} = ${formatValue(point.y)}${tag}`)
    }
    el('status').replaceChildren(
      ...parts.flatMap((part, i) => [...(i ? [' · '] : []), make('span', {}, part)]),
    )
  }

  function setAngle(next) {
    angle = next
    if (target) {
      const basic = compile(target.source, { angle })
      target = { source: target.source, fn: basic.ok ? basic.fn : null }
    }
    for (const chip of el('options').querySelectorAll('[data-angle]'))
      chip.setAttribute('aria-pressed', String(chip.dataset.angle === angle))
    renderStatus()
  }

  el('options').addEventListener('click', (event) => {
    const chip = event.target.closest('.chip')
    if (!chip) return
    if (chip.id === 'toggle-keypoints') {
      showKeyPoints = !showKeyPoints
      chip.setAttribute('aria-pressed', String(showKeyPoints))
      chart?.setShowKeyPoints?.(showKeyPoints)
      return
    }
    if (chip.id === 'keypad-toggle') {
      const keysEl = el('keys')
      const nextOpen = keysEl.hidden
      keysEl.hidden = !nextOpen
      chip.setAttribute('aria-expanded', String(nextOpen))
      return
    }
    if (chip.dataset.angle) {
      if (chip.dataset.angle === angle) return
      setAngle(chip.dataset.angle)
      plot()
      save()
    } else if (chip.dataset.panel) {
      const panel = el(chip.getAttribute('aria-controls'))
      const open = panel.hidden
      panel.hidden = !open
      chip.setAttribute('aria-expanded', String(open))
      syncView()
    }
  })

  // Toolbar controls
  el('undo')?.addEventListener('click', () => {
    if (!undoStack.length) return
    redoStack.push(lastSnapshot)
    restoreSnapshot(undoStack.pop())
  })
  el('redo')?.addEventListener('click', () => {
    if (!redoStack.length) return
    undoStack.push(lastSnapshot)
    restoreSnapshot(redoStack.pop())
  })
  el('export-png')?.addEventListener('click', () => {
    const dataUrl = mode === '3d' ? chart3d?.exportPng?.() : chart?.exportPng?.()
    if (!dataUrl) return
    const a = doc.createElement('a')
    a.href = dataUrl
    a.download = `chart-maker-${mode}.png`
    a.click()
  })
  el('reset-defaults')?.addEventListener('click', () => {
    stopAllAnimations()
    applyInitialExpressions(initialConfig)
    dirtyWorkspace = true
    pushHistory()
    renderRows()
    plot()
    if (mode === '3d') chart3d?.reset()
    else chart?.reset()
    save()
  })
  el('drawer-toggle')?.addEventListener('click', () => {
    const side = el('side')
    const open = side.hidden
    side.hidden = !open
    el('drawer-toggle').setAttribute('aria-expanded', String(open))
  })

  // 3D camera & visual controls
  el('cam3d')?.addEventListener('click', (event) => {
    const btn = event.target.closest('button')
    if (!btn) return
    if (btn.dataset.cam) {
      chart3d?.setCamera(btn.dataset.cam)
      return
    }
    if (btn.id === 'toggle-ortho') {
      ortho3d = !ortho3d
      btn.setAttribute('aria-pressed', String(ortho3d))
      chart3d?.setOrtho(ortho3d)
    } else if (btn.id === 'toggle-grid3d') {
      grid3d = !grid3d
      btn.setAttribute('aria-pressed', String(grid3d))
      chart3d?.setVisuals({ grid: grid3d })
    } else if (btn.id === 'toggle-contours') {
      contours3d = !contours3d
      btn.setAttribute('aria-pressed', String(contours3d))
      chart3d?.setVisuals({ contours: contours3d })
    } else if (btn.id === 'toggle-slice') {
      sliceEnabled = !sliceEnabled
      btn.setAttribute('aria-pressed', String(sliceEnabled))
      if (el('slice-ctl')) el('slice-ctl').hidden = !sliceEnabled
      chart3d?.setVisuals({ slice: sliceEnabled ? sliceZ : null })
    }
  })

  el('slice-z')?.addEventListener('input', (event) => {
    sliceZ = Number(event.target.value)
    if (el('slice-z-val')) el('slice-z-val').textContent = formatValue(sliceZ)
    if (sliceEnabled) chart3d?.setVisuals({ slice: sliceZ })
  })

  function syncView() {
    renderTable()
    if (el('ranges').hidden) return
    const view = mode === '3d' ? bounds3d : chart?.view
    if (!view) return
    for (const input of el('ranges').querySelectorAll('input')) {
      if (input === doc.activeElement) continue
      const v = view[input.dataset.range]
      if (typeof v === 'number' && Number.isFinite(v)) {
        input.value = formatBound(v)
        input.removeAttribute('aria-invalid')
      }
    }
  }

  el('ranges').addEventListener('change', (event) => {
    const input = event.target.closest('input')
    if (!input) return
    const value = Number(input.value.replace('−', '-'))
    if (mode === '3d') {
      const next = { ...bounds3d, [input.dataset.range]: value }
      const ok =
        Number.isFinite(value) && next.xMin < next.xMax && next.yMin < next.yMax && next.zMin < next.zMax
      input.setAttribute('aria-invalid', String(!ok))
      if (ok) {
        bounds3d = next
        chart3d?.setBounds(bounds3d)
        const s = el('slice-z')
        if (s) {
          s.min = String(bounds3d.zMin)
          s.max = String(bounds3d.zMax)
        }
      }
      return
    }
    const next = { ...chart.view, [input.dataset.range]: value }
    const ok = Number.isFinite(value) && next.xMin < next.xMax && next.yMin < next.yMax
    input.setAttribute('aria-invalid', String(!ok))
    if (ok) chart.setView(next)
  })

  function activeChallengeExpression() {
    if (challengeType === 'sliders') return initialConfig.template || functions[0] || ''
    const idx = functions.findIndex((_, i) => !lockedRowSet.has(i) && !hiddenHelperSet.has(i))
    return functions[idx >= 0 ? idx : 0] ?? ''
  }

  function isExpressionValidForSubmit(expression) {
    if (!expression.trim()) return false
    if (challengeType === 'match3d' || mode === '3d') {
      const sys = compileSystem([expression], { angle, mode: '3d', sliderValues })
      return Boolean(sys.rows[0]?.ok)
    }
    if (compile(expression, { angle }).ok) return true
    const sys = compileSystem([expression], { angle, mode: 'scientific', sliderValues })
    return Boolean(sys.rows[0]?.ok)
  }

  el('submit').addEventListener('click', async () => {
    const result = el('result')
    if (!isChallenge() || submitting) return
    const expression = activeChallengeExpression()
    if (challengeType !== 'sliders' && !isExpressionValidForSubmit(expression)) {
      result.textContent = 'Finish your function first.'
      return
    }
    submitting = true
    el('submit').disabled = true
    result.textContent = 'Checking…'
    try {
      const activityMap = {
        match: 'match_graph',
        match3d: 'match_graph_3d',
        sliders: 'match_sliders',
        points: 'match_points',
      }
      const activity = activityMap[challengeType] ?? 'match_graph'
      const hasSliders = Object.keys(sliderValues).length > 0
      const payload =
        challengeType === 'sliders' || hasSliders
          ? { expression, sliders: { ...sliderValues } }
          : { expression }
      const response = await alex.submit(payload, { activity })
      const score = typeof response?.score === 'number' ? response.score : null
      if (score === null) {
        result.textContent = 'Submitted.'
      } else if (score >= 1) {
        result.textContent =
          challengeType === 'points'
            ? 'Your graph passes through all target points.'
            : challengeType === 'match3d'
              ? 'It matches the target 3D surface.'
              : 'It matches the target graph.'
      } else {
        result.textContent =
          challengeType === 'points'
            ? 'Not yet. Make sure your graph passes through every target point.'
            : 'Not yet. Compare your graph with the target.'
      }
    } catch {
      result.textContent = 'Could not check your function. Try again.'
    } finally {
      submitting = false
      el('submit').disabled = false
    }
  })

  el('reset').addEventListener('click', () => {
    if (mode === '3d') chart3d?.reset()
    else chart?.reset()
    syncView()
  })

  const later = (fn) => (typeof requestAnimationFrame === 'function' ? requestAnimationFrame(fn) : setTimeout(fn))
  for (const type of ['pointerup', 'wheel']) el('chart').addEventListener(type, () => later(syncView))

  function save() {
    if (!saving) return
    if (!dirtyWorkspace) {
      alex.persistState({ mode, angle })
      return
    }
    const payload = { mode, angle, functions: [...functions] }
    if (Object.keys(sliderValues).length) payload.sliders = { ...sliderValues }
    if (hiddenRowSet.size) payload.hiddenRows = [...hiddenRowSet]
    if (rowColors.size) payload.colors = Object.fromEntries(rowColors)
    alex.persistState(payload)
  }

  el('modes').addEventListener('click', (event) => {
    const button = event.target.closest('[data-mode]')
    if (!button || locked || button.dataset.mode === mode) return
    setMode(button.dataset.mode)
    plot()
    save()
  })

  function applyInitialExpressions(config) {
    lockedRowSet = new Set(config.lockedRows)
    hiddenHelperSet = new Set(config.hiddenRows)
    hiddenRowSet = new Set()
    rowColors = new Map()
    sliderValues = {}
    sliderBounds = {}
    for (const s of config.sliders) {
      sliderValues[s.name] = s.value
      sliderBounds[s.name] = { min: s.min, max: s.max, step: s.step }
    }
    if (config.challengeType === 'sliders' && config.template) {
      functions = [config.template, ...config.functions.filter((f) => f !== config.template)]
    } else if (config.challengeType && config.functions.length === 0) {
      functions = ['']
    } else if (config.functions.length) {
      functions = [...config.functions]
    } else if (config.mode === '3d' || config.lockedMode === '3d') {
      functions = ['z = sin(x)*cos(y)']
    } else {
      functions = ['sin(x)']
    }
    lastGood = []
    active = 0
  }

  function updateChallengeBanner() {
    const task = el('task')
    const check = el('check')
    const prompt = el('task-prompt')
    const legend = el('task-legend')
    const submitBtn = el('submit')
    const activeCh = isChallenge()
    task.hidden = check.hidden = !activeCh
    if (!activeCh) return

    if (challengeType === 'match3d') {
      if (prompt) prompt.textContent = 'Type a 3D equation that draws the target surface.'
      if (legend) legend.hidden = false
      if (submitBtn) submitBtn.textContent = 'Check my surface'
    } else if (challengeType === 'sliders') {
      if (prompt) prompt.textContent = 'Adjust the sliders so your graph matches the target.'
      if (legend) legend.hidden = false
      if (submitBtn) submitBtn.textContent = 'Check my sliders'
    } else if (challengeType === 'points') {
      if (prompt) prompt.textContent = 'Type an equation whose graph passes through every marked point.'
      if (legend) legend.hidden = true
      if (submitBtn) submitBtn.textContent = 'Check my graph'
    } else {
      if (prompt) prompt.textContent = 'Type a function that draws the target graph.'
      if (legend) legend.hidden = false
      if (submitBtn) submitBtn.textContent = 'Check my function'
    }
  }

  alex.onHost(({ type, payload }) => {
    if (type !== 'init') return
    stopAllAnimations()
    chart?.destroy()
    chart = null
    destroyChart3D()
    author?.destroy()
    author = null

    const config = readConfig(payload?.content)
    initialConfig = config
    bounds3d = bounds3dOptions(config)

    const isAuthor = payload?.mode === 'author'
    el('side').hidden = app.querySelector('.top').hidden = isAuthor
    if (isAuthor) {
      openAuthor(config)
      return
    }

    const saved = payload?.state && typeof payload.state === 'object' ? payload.state : {}
    challengeType = config.challengeType
    target = config.target ? { source: config.target } : null
    targetPoints = config.targetPoints
    authorAngle = config.angle

    applyInitialExpressions(config)

    // Restore persisted learner state when returning to a lesson
    dirtyWorkspace = false
    if (Array.isArray(saved.functions) && saved.functions.length && !config.modeLock) {
      functions = saved.functions.map((f) => String(f ?? ''))
      dirtyWorkspace = true
    }
    if (saved.sliders && typeof saved.sliders === 'object') {
      for (const [k, v] of Object.entries(saved.sliders)) {
        if (typeof v === 'number' && Number.isFinite(v)) sliderValues[k] = v
      }
      dirtyWorkspace = true
    }
    if (Array.isArray(saved.hiddenRows)) {
      hiddenRowSet = new Set(saved.hiddenRows.filter(Number.isInteger))
    }
    if (saved.colors && typeof saved.colors === 'object') {
      for (const [k, v] of Object.entries(saved.colors)) {
        if (typeof v === 'string') rowColors.set(Number(k), v)
      }
    }

    lockedMode = config.lockedMode ?? (challengeType === 'match3d' ? '3d' : null)
    locked = Boolean(lockedMode)
    saving = !payload?.mode || payload.mode === 'learn'
    el('modes').hidden = locked

    updateChallengeBanner()
    for (const chip of el('options').querySelectorAll('[data-angle]')) chip.hidden = isChallenge()
    const learnerAngle = !isChallenge() && (saved.angle === 'deg' || saved.angle === 'rad') ? saved.angle : null
    setAngle(learnerAngle ?? authorAngle)

    const options = viewOptions(config)
    point = null
    options.onPoint = (next) => {
      point = next
      renderStatus()
    }
    chart = createChart(el('chart'), options)
    chart.setShowKeyPoints?.(showKeyPoints)

    const initialMode =
      lockedMode ??
      (saved.mode === '3d' || saved.mode === 'scientific' || saved.mode === 'normal'
        ? saved.mode
        : config.mode ?? (challengeType === 'sliders' ? 'scientific' : 'normal'))

    undoStack = []
    redoStack = []
    lastSnapshot = snapshotState()
    updateHistoryButtons()

    setMode(initialMode)
    plot()
  })

  /** The settings form, with the chart previewing its functions, target and ranges. */
  function openAuthor(config) {
    el('modes').hidden = true
    locked = true
    saving = false
    let framed = null
    let previewMode = null
    author = mountAuthor(doc, {
      alex,
      settings: config,
      draw({ functions: shown, items, target: goal, targetItem, targetPoints: pts, x, y, z, mode: nextMode }) {
        const is3d = nextMode === '3d'
        el('chart').hidden = is3d
        if (el('chart3d')) el('chart3d').hidden = !is3d
        if (el('cam3d')) el('cam3d').hidden = !is3d

        if (is3d) {
          if (previewMode !== '3d') {
            chart?.destroy()
            chart = null
            framed = null
            previewMode = '3d'
          }
          bounds3d = bounds3dOptions({ x, y, z })
          const list = (items ?? []).filter(Boolean).map((it, idx) => ({ ...it, colorIndex: idx }))
          if (targetItem) list.push({ ...targetItem, colorIndex: 3, opacity: 0.45 })
          ensureChart3D().then((c) => {
            if (!c || !author) return
            c.setBounds(bounds3d)
            c.setItems(list, (pts ?? []).filter((p) => p.length === 3))
          })
          return
        }

        if (previewMode === '3d') {
          destroyChart3D()
          previewMode = '2d'
        }
        const ranges = JSON.stringify([x, y])
        if (ranges !== framed || !chart) {
          chart?.destroy()
          chart = createChart(el('chart'), viewOptions({ x, y }))
          framed = ranges
        }
        const hasRich =
          typeof chart.setItems === 'function' &&
          ((pts && pts.length > 0) ||
            (items ?? []).some((it) => it && it.kind !== 'explicit') ||
            (targetItem && targetItem.kind !== 'explicit'))
        if (hasRich) {
          const all = (items ?? []).map((it, idx) => (it ? { ...it, colorIndex: idx } : null))
          if (targetItem) all.push({ ...targetItem, colorIndex: 3, dashed: true })
          chart.setItems(all, (pts ?? []).filter((p) => p.length === 2))
        } else {
          chart.setCurves(goal ? [shown[0] ?? null, null, null, goal] : shown)
        }
      },
    })
  }

  alex.ready([])

  return {
    destroy() {
      stopAllAnimations()
      doc.removeEventListener('keydown', onKey)
      author?.destroy()
      chart?.destroy()
      destroyChart3D()
    },
  }
}
