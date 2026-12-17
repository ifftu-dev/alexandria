// Chart Maker's canvas chart: y = f(x) curves on a grid, framed on the first
// plot, moved with drag/pinch/wheel, tap to read a point. Plain ES module, no
// dependencies. Curves are plain functions (x) => number, so the chart does
// not care how they were parsed.

const EPS = 1e-9

/** Decimal exponent of a tick step (step = mantissa × 10^exponent). */
function stepParts(raw) {
  const exponent = Math.floor(Math.log10(raw))
  const norm = raw / 10 ** exponent
  if (norm < Math.SQRT2) return [1, exponent]
  if (norm < Math.sqrt(10)) return [2, exponent]
  if (norm < Math.sqrt(50)) return [5, exponent]
  return [1, exponent + 1]
}

function scaled(mantissa, exponent) {
  return exponent >= 0 ? mantissa * 10 ** exponent : mantissa / 10 ** -exponent
}

/** A 1, 2 or 5 × 10ⁿ step giving about `count` ticks across `span`. */
export function tickStep(span, count) {
  const [m, e] = stepParts(Math.abs(span) / Math.max(1, count))
  return scaled(m, e)
}

/** Decimal places needed to write multiples of `step` exactly. */
export function stepDecimals(step) {
  return Math.max(0, -Math.floor(Math.log10(step) + EPS))
}

/** Multiples of a nice step that fall inside [min, max]. */
export function ticks(min, max, count) {
  const step = tickStep(max - min, count)
  const decimals = Math.min(20, stepDecimals(step))
  const out = []
  const first = Math.ceil(min / step - EPS)
  const last = Math.floor(max / step + EPS)
  for (let i = first; i <= last; i++) out.push(Number((i * step).toFixed(decimals)) + 0)
  return out
}

const SUPERSCRIPT = { '-': '⁻', 0: '⁰', 1: '¹', 2: '²', 3: '³', 4: '⁴', 5: '⁵', 6: '⁶', 7: '⁷', 8: '⁸', 9: '⁹' }
const MINUS = '−'

function trimZeros(text) {
  return text.includes('.') ? text.replace(/\.?0+$/, '') : text
}

/** Label for a tick at `value` on an axis stepping by `step`. */
export function formatTick(value, step) {
  if (Math.abs(value) < Math.abs(step) * EPS) return '0'
  const sign = value < 0 ? MINUS : ''
  const size = Math.abs(value)
  if (step >= 1e6 || step < 1e-4) {
    const [mantissa, exponent] = size.toExponential(6).split('e')
    const power = String(Number(exponent)).replace(/./g, (c) => SUPERSCRIPT[c])
    return `${sign}${trimZeros(mantissa)}×10${power}`
  }
  return sign + trimZeros(size.toFixed(stepDecimals(step)))
}

// A view is the visible data rectangle { xMin, xMax, yMin, yMax }; a size is
// the chart's CSS-pixel box { width, height }. Screen y grows downwards.

/** Screen position [px, py] of the data point (x, y). */
export function toScreen(view, size, x, y) {
  return [
    ((x - view.xMin) / (view.xMax - view.xMin)) * size.width,
    ((view.yMax - y) / (view.yMax - view.yMin)) * size.height,
  ]
}

/** Data point [x, y] under the screen position (px, py). */
export function toData(view, size, px, py) {
  return [
    view.xMin + (px / size.width) * (view.xMax - view.xMin),
    view.yMax - (py / size.height) * (view.yMax - view.yMin),
  ]
}

/** The view after the pointer drags the content by (dx, dy) screen pixels. */
export function panView(view, size, dx, dy) {
  const sx = (dx / size.width) * (view.xMax - view.xMin)
  const sy = (dy / size.height) * (view.yMax - view.yMin)
  return { xMin: view.xMin - sx, xMax: view.xMax - sx, yMin: view.yMin + sy, yMax: view.yMax + sy }
}

/** The view zoomed in by `factor` (> 1 closer) about screen point (px, py). */
export function zoomView(view, size, factor, px, py) {
  const [cx, cy] = toData(view, size, px, py)
  return {
    xMin: cx - (cx - view.xMin) / factor,
    xMax: cx + (view.xMax - cx) / factor,
    yMin: cy - (cy - view.yMin) / factor,
    yMax: cy + (view.yMax - cy) / factor,
  }
}

const EDGE_STEPS = 24
const BREAK_DEPTH = 10

/** f(x) as a finite number, or NaN where it is undefined or throws. */
function evaluate(fn, x) {
  try {
    const y = fn(x)
    return typeof y === 'number' && Number.isFinite(y) ? y : NaN
  } catch {
    return NaN
  }
}

/**
 * Samples a curve across the view's width as polyline segments of [x, y]
 * points. The line breaks where the curve is undefined (ln of negatives) and
 * at jumps (tan, 1/x), and each piece is followed right up to the break so it
 * runs off the edge of the chart rather than stopping short.
 */
export function sampleCurve(fn, view, samples = 400) {
  const f = (x) => evaluate(fn, x)
  const n = Math.max(1, Math.round(samples))
  const width = view.xMax - view.xMin
  // Only steps taller than this are examined for a jump.
  const tall = (view.yMax - view.yMin) / 4
  let budget = n * 8
  const segments = []
  let current = null
  const add = (x, y) => (current ??= []).push([x, y])
  const close = () => {
    if (current) segments.push(current)
    current = null
  }

  // The last defined x between a defined `from` and an undefined `to`.
  const edge = (from, to) => {
    let lo = from
    let hi = to
    for (let i = 0; i < EDGE_STEPS; i++) {
      const mid = (lo + hi) / 2
      if (Number.isNaN(f(mid))) hi = mid
      else lo = mid
    }
    return lo
  }

  // A tiny [x1, x2] holding a jump between a and b, or null if the curve is
  // continuous there. A continuous curve's steps shrink as the interval
  // halves and stay monotonic; a jump stays tall and overshoots.
  const jump = (a, ya, b, yb, depth) => {
    if (Math.abs(yb - ya) <= tall || budget-- <= 0) return null
    const m = (a + b) / 2
    const ym = f(m)
    if (Number.isNaN(ym)) return [a, b]
    if (depth === 0) return ym >= Math.min(ya, yb) && ym <= Math.max(ya, yb) ? null : [a, b]
    return jump(a, ya, m, ym, depth - 1) ?? jump(m, ym, b, yb, depth - 1)
  }

  let px = view.xMin
  let py = f(px)
  if (!Number.isNaN(py)) add(px, py)
  for (let i = 1; i <= n; i++) {
    const x = view.xMin + (i * width) / n
    const y = f(x)
    const had = !Number.isNaN(py)
    const has = !Number.isNaN(y)
    if (had && has) {
      const gap = jump(px, py, x, y, BREAK_DEPTH)
      if (gap) {
        if (gap[0] !== px) add(gap[0], f(gap[0]))
        close()
        if (gap[1] !== x) add(gap[1], f(gap[1]))
      }
      add(x, y)
    } else if (had) {
      const end = edge(px, x)
      if (end !== px) add(end, f(end))
      close()
    } else if (has) {
      const start = edge(x, px)
      if (start !== x) add(start, f(start))
      add(x, y)
    }
    px = x
    py = y
  }
  close()
  return segments
}

export const DEFAULT_X_RANGE = Object.freeze({ xMin: -10, xMax: 10 })
const FRAME_SAMPLES = 400

/**
 * The view a fresh chart opens on: the given x range (−10 to 10 unless the
 * author set one) and a y range that fits every curve. Values far outside
 * the bulk of the curve (tan's poles) are left out so the shape stays
 * readable.
 */
export function frameFor(curves, xRange = DEFAULT_X_RANGE) {
  const { xMin, xMax } = xRange
  const ys = []
  for (const fn of curves) {
    if (typeof fn !== 'function') continue
    for (let i = 0; i <= FRAME_SAMPLES; i++) {
      const y = evaluate(fn, xMin + (i * (xMax - xMin)) / FRAME_SAMPLES)
      if (!Number.isNaN(y)) ys.push(y)
    }
  }
  if (ys.length === 0) return { xMin, xMax, yMin: -10, yMax: 10 }
  ys.sort((a, b) => a - b)
  const quantile = (q) => ys[Math.round(q * (ys.length - 1))]
  const lo = quantile(0.05)
  const hi = quantile(0.95)
  // Reach out to the true extremes unless they are far beyond the bulk.
  const yMin = Math.max(ys[0], lo - (hi - lo))
  const yMax = Math.min(ys.at(-1), hi + (hi - lo))
  const pad = yMax > yMin ? (yMax - yMin) * 0.1 : Math.max(Math.abs(yMin) * 0.5, 1)
  return { xMin, xMax, yMin: yMin - pad, yMax: yMax + pad }
}

/** How far (CSS px) from a curve a tap may land and still read it. */
export const TAP_RADIUS = 32

/**
 * The point on the curve nearest the screen position (px, py), measured on
 * screen, as { index, x, y } with y = curves[index](x); null when no curve
 * passes within `radius` pixels.
 */
export function nearestPoint(curves, view, size, px, py, radius = TAP_RADIUS) {
  let best = null
  let bestDistance = radius
  for (let index = 0; index < curves.length; index++) {
    const fn = curves[index]
    if (typeof fn !== 'function') continue
    for (let sx = px - radius; sx <= px + radius; sx += 0.5) {
      const [x] = toData(view, size, sx, py)
      const y = evaluate(fn, x)
      if (Number.isNaN(y)) continue
      const sy = toScreen(view, size, x, y)[1]
      const distance = Math.hypot(sx - px, sy - py)
      if (distance <= bestDistance) {
        bestDistance = distance
        best = { index, x, y }
      }
    }
  }
  return best
}

// Fallbacks for when the page runs outside the app (the host copies its
// --theme-* tokens onto <html>; see PluginIframe.vue).
const FALLBACK = {
  light: {
    foreground: '#14181d',
    'muted-foreground': '#5b6474',
    card: '#ffffff',
    border: '#d0d5dd',
    primary: '#4f46e5',
    error: '#dc2626',
    success: '#16a34a',
    warning: '#d97706',
  },
  dark: {
    foreground: '#eef1f4',
    'muted-foreground': '#98a2b3',
    card: '#1f242c',
    border: '#2a3038',
    primary: '#818cf8',
    error: '#f87171',
    success: '#4ade80',
    warning: '#fbbf24',
  },
}

/**
 * Chart colours from the host theme. `read(name)` returns a CSS custom
 * property's value ('' when unset), e.g. from getComputedStyle.
 */
export const EXTRA_PALETTE = ['#0ea5e9', '#a855f7', '#ec4899', '#14b8a6', '#f97316', '#6366f1']

export function curveColor(colours, index) {
  const palette = [...colours.curves, ...EXTRA_PALETTE]
  return palette[((index % palette.length) + palette.length) % palette.length]
}

export function chartColors(read, dark = false) {
  const fallback = dark ? FALLBACK.dark : FALLBACK.light
  const token = (name) => read(`--theme-${name}`).trim() || fallback[name]
  return {
    curves: ['primary', 'error', 'success', 'warning'].map(token),
    grid: token('border'),
    axis: token('muted-foreground'),
    text: token('muted-foreground'),
    label: token('foreground'),
    labelBackground: token('card'),
  }
}

// ── Marching Squares (2D implicit curves & inequalities) ────────────────────

// Lookup table for marching squares edge crossings (bitmask: BL=1, BR=2, TR=4, TL=8).
// Edges: 0=bottom(BL-BR), 1=right(BR-TR), 2=top(TR-TL), 3=left(TL-BL).
const MS_TABLE = [
  [],
  [[3, 0]],
  [[0, 1]],
  [[3, 1]],
  [[1, 2]],
  [[3, 2], [0, 1]],
  [[0, 2]],
  [[3, 2]],
  [[2, 3]],
  [[0, 2]],
  [[0, 3], [1, 2]],
  [[1, 2]],
  [[1, 3]],
  [[0, 1]],
  [[3, 0]],
  [],
]

export function sampleImplicit2d(fnXY, view, cols = 96, rows = 72) {
  const dx = (view.xMax - view.xMin) / cols
  const dy = (view.yMax - view.yMin) / rows
  const grid = new Float64Array((cols + 1) * (rows + 1))
  for (let j = 0; j <= rows; j++) {
    const y = view.yMin + j * dy
    for (let i = 0; i <= cols; i++) {
      const x = view.xMin + i * dx
      let v
      try {
        v = fnXY(x, y)
      } catch {
        v = NaN
      }
      grid[j * (cols + 1) + i] = Number.isFinite(v) ? v : NaN
    }
  }

  const segments = []
  const interp = (a, b, va, vb) => {
    const denom = vb - va
    if (Math.abs(denom) < 1e-12) return (a + b) * 0.5
    const t = Math.max(0, Math.min(1, -va / denom))
    return a + t * (b - a)
  }

  for (let j = 0; j < rows; j++) {
    const y0 = view.yMin + j * dy
    const y1 = y0 + dy
    for (let i = 0; i < cols; i++) {
      const idx = j * (cols + 1) + i
      const vBL = grid[idx]
      const vBR = grid[idx + 1]
      const vTR = grid[idx + cols + 2]
      const vTL = grid[idx + cols + 1]
      if (Number.isNaN(vBL) || Number.isNaN(vBR) || Number.isNaN(vTR) || Number.isNaN(vTL)) continue
      const mask = (vBL >= 0 ? 1 : 0) | (vBR >= 0 ? 2 : 0) | (vTR >= 0 ? 4 : 0) | (vTL >= 0 ? 8 : 0)
      const pairs = MS_TABLE[mask]
      if (!pairs.length) continue
      const x0 = view.xMin + i * dx
      const x1 = x0 + dx
      const edgePt = (e) => {
        if (e === 0) return [interp(x0, x1, vBL, vBR), y0]
        if (e === 1) return [x1, interp(y0, y1, vBR, vTR)]
        if (e === 2) return [interp(x1, x0, vTR, vTL), y1]
        return [x0, interp(y1, y0, vTL, vBL)]
      }
      for (const [eA, eB] of pairs) segments.push([edgePt(eA), edgePt(eB)])
    }
  }
  return { segments, grid, cols, rows, dx, dy }
}

/** Find auto-highlighted key points (roots, y-intercept, local extrema, intersections). */
export function findKeyPoints(items, view) {
  const pts = []
  const explicit = items.filter((it) => it && it.kind === 'explicit' && typeof it.fn === 'function' && !it.hidden)
  const N = 160
  const dx = (view.xMax - view.xMin) / N

  const pushUnique = (pt) => {
    if (!Number.isFinite(pt.x) || !Number.isFinite(pt.y)) return
    if (pt.x < view.xMin || pt.x > view.xMax || pt.y < view.yMin || pt.y > view.yMax) return
    const tolX = (view.xMax - view.xMin) * 0.015
    const tolY = (view.yMax - view.yMin) * 0.015
    if (pts.some((p) => Math.abs(p.x - pt.x) < tolX && Math.abs(p.y - pt.y) < tolY)) return
    pts.push(pt)
  }

  // Bisect f(x) = 0 on [a, b]
  const bisect = (f, a, b) => {
    let lo = a
    let hi = b
    let flo = f(lo)
    for (let k = 0; k < 20; k++) {
      const mid = 0.5 * (lo + hi)
      const fm = f(mid)
      if (!Number.isFinite(fm)) return NaN
      if (flo * fm <= 0) hi = mid
      else {
        lo = mid
        flo = fm
      }
    }
    return 0.5 * (lo + hi)
  }

  for (const item of explicit) {
    const f = (x) => evaluate(item.fn, x)
    // y-intercept
    if (view.xMin <= 0 && view.xMax >= 0) {
      const y0 = f(0)
      if (!Number.isNaN(y0)) pushUnique({ x: 0, y: y0, kind: 'intercept', index: item.colorIndex })
    }
    let prevX = view.xMin
    let prevY = f(prevX)
    let prevSlope = NaN
    for (let i = 1; i <= N && pts.length < 36; i++) {
      const x = view.xMin + i * dx
      const y = f(x)
      if (!Number.isNaN(prevY) && !Number.isNaN(y)) {
        // Root (x-intercept)
        if (prevY * y < 0 && Math.abs(y - prevY) < (view.yMax - view.yMin) * 2) {
          const rx = bisect(f, prevX, x)
          if (Number.isFinite(rx)) pushUnique({ x: rx, y: 0, kind: 'root', index: item.colorIndex })
        } else if (Math.abs(y) < (view.yMax - view.yMin) * 1e-4) {
          pushUnique({ x, y: 0, kind: 'root', index: item.colorIndex })
        }
        // Local extremum via slope sign change
        const slope = (y - prevY) / dx
        if (Number.isFinite(prevSlope) && prevSlope * slope < 0 && Math.abs(slope - prevSlope) < 1e4) {
          const mx = prevX
          const my = f(mx)
          if (!Number.isNaN(my)) pushUnique({ x: mx, y: my, kind: 'extremum', index: item.colorIndex })
        }
        prevSlope = slope
      } else {
        prevSlope = NaN
      }
      prevX = x
      prevY = y
    }
  }

  // Pairwise intersections between explicit curves
  for (let a = 0; a < explicit.length; a++) {
    for (let b = a + 1; b < explicit.length; b++) {
      const fa = (x) => evaluate(explicit[a].fn, x)
      const fb = (x) => evaluate(explicit[b].fn, x)
      const diff = (x) => fa(x) - fb(x)
      let px = view.xMin
      let pd = diff(px)
      for (let i = 1; i <= N && pts.length < 48; i++) {
        const x = view.xMin + i * dx
        const d = diff(x)
        if (Number.isFinite(pd) && Number.isFinite(d) && pd * d <= 0 && Math.abs(d - pd) < (view.yMax - view.yMin) * 2) {
          const ix = bisect(diff, px, x)
          const iy = fa(ix)
          if (Number.isFinite(ix) && Number.isFinite(iy)) {
            pushUnique({ x: ix, y: iy, kind: 'intersection', index: explicit[a].colorIndex })
          }
        }
        px = x
        pd = d
      }
    }
  }
  return pts
}

// ── Canvas ─────────────────────────────────────────────────────────────────

const FONT = "11px -apple-system, BlinkMacSystemFont, 'Segoe UI', system-ui, sans-serif"
const READOUT_FONT = "600 12px -apple-system, BlinkMacSystemFont, 'Segoe UI', system-ui, sans-serif"
const TAP_SLOP = 6
const TAP_MS = 600

/** Whether any curve has a defined value somewhere across the x range. */
function hasValues(curves, { xMin, xMax }) {
  return curves.some((fn) => {
    if (typeof fn !== 'function') return false
    for (let i = 0; i <= 100; i++) {
      if (!Number.isNaN(evaluate(fn, xMin + (i * (xMax - xMin)) / 100))) return true
    }
    return false
  })
}

/** A view still worth showing: finite, ordered and not absurdly zoomed. */
function usable(view) {
  const spans = [view.xMax - view.xMin, view.yMax - view.yMin]
  const reach = Math.max(...Object.values(view).map(Math.abs), 1)
  return Object.values(view).every(Number.isFinite) && spans.every((s) => s > reach * 1e-12 && s < 1e15)
}

function drawRichItems(ctx, size, view, items, colours, targetPoints, keyPoints) {
  const { width, height } = size
  const limit = height * 4
  const colorOf = (item, fallbackIdx) =>
    item.color || curveColor(colours, item.colorIndex ?? fallbackIdx)

  items.forEach((item, idx) => {
    if (!item || item.hidden) return
    const col = colorOf(item, idx)
    const alpha = typeof item.opacity === 'number' ? item.opacity : 1
    ctx.save()
    ctx.globalAlpha = alpha
    ctx.strokeStyle = col
    ctx.fillStyle = col
    ctx.lineWidth = item.dashed ? 2.25 : 2.25
    ctx.lineJoin = 'round'
    ctx.lineCap = 'round'
    if (item.dashed) ctx.setLineDash([7, 5])

    if (item.kind === 'explicit' && typeof item.fn === 'function') {
      ctx.beginPath()
      for (const segment of sampleCurve(item.fn, view, Math.round(width))) {
        segment.forEach(([x, y], i) => {
          const [sx, sy] = toScreen(view, size, x, y)
          const clamped = Math.min(Math.max(sy, -limit), height + limit)
          if (i === 0) ctx.moveTo(sx, clamped)
          else ctx.lineTo(sx, clamped)
        })
      }
      ctx.stroke()
    } else if (item.kind === 'integral' && typeof item.fn === 'function') {
      // Shaded area under curve from lo to hi
      const [a, b] = item.getRange ? item.getRange() : [0, 1]
      if (Number.isFinite(a) && Number.isFinite(b) && a !== b) {
        const lo = Math.min(a, b)
        const hi = Math.max(a, b)
        const steps = 120
        const [, y0] = toScreen(view, size, lo, 0)
        ctx.save()
        ctx.globalAlpha = 0.22 * alpha
        ctx.beginPath()
        ctx.moveTo(toScreen(view, size, lo, 0)[0], y0)
        for (let i = 0; i <= steps; i++) {
          const x = lo + ((hi - lo) * i) / steps
          const y = evaluate(item.fn, x)
          if (Number.isFinite(y)) {
            const [sx, sy] = toScreen(view, size, x, y)
            ctx.lineTo(sx, Math.min(Math.max(sy, -limit), height + limit))
          }
        }
        ctx.lineTo(toScreen(view, size, hi, 0)[0], y0)
        ctx.closePath()
        ctx.fill()
        ctx.restore()
      }
      // Draw integrand curve on top
      ctx.beginPath()
      for (const segment of sampleCurve(item.fn, view, Math.round(width))) {
        segment.forEach(([x, y], i) => {
          const [sx, sy] = toScreen(view, size, x, y)
          const clamped = Math.min(Math.max(sy, -limit), height + limit)
          if (i === 0) ctx.moveTo(sx, clamped)
          else ctx.lineTo(sx, clamped)
        })
      }
      ctx.stroke()
    } else if (item.kind === 'polar' && typeof item.fn === 'function') {
      const tMin = item.thetaMin ?? 0
      const tMax = item.thetaMax ?? Math.PI * 2
      const steps = 480
      ctx.beginPath()
      let open = false
      for (let i = 0; i <= steps; i++) {
        const th = tMin + ((tMax - tMin) * i) / steps
        const r = evaluate(item.fn, th)
        if (!Number.isFinite(r)) {
          open = false
          continue
        }
        const [sx, sy] = toScreen(view, size, r * Math.cos(th), r * Math.sin(th))
        if (!open) {
          ctx.moveTo(sx, sy)
          open = true
        } else {
          ctx.lineTo(sx, sy)
        }
      }
      ctx.stroke()
    } else if (item.kind === 'parametric2d' && typeof item.fn === 'function') {
      const tMin = item.tMin ?? 0
      const tMax = item.tMax ?? Math.PI * 2
      const steps = 400
      ctx.beginPath()
      let open = false
      for (let i = 0; i <= steps; i++) {
        const t = tMin + ((tMax - tMin) * i) / steps
        let pair
        try {
          pair = item.fn(t)
        } catch {
          pair = [NaN, NaN]
        }
        const [x, y] = pair
        if (!Number.isFinite(x) || !Number.isFinite(y)) {
          open = false
          continue
        }
        const [sx, sy] = toScreen(view, size, x, y)
        if (!open) {
          ctx.moveTo(sx, sy)
          open = true
        } else {
          ctx.lineTo(sx, sy)
        }
      }
      ctx.stroke()
    } else if (item.kind === 'implicit2d' && typeof item.fnXY === 'function') {
      const { segments } = sampleImplicit2d(item.fnXY, view, 96, 72)
      ctx.beginPath()
      for (const [[x1, y1], [x2, y2]] of segments) {
        const [sx1, sy1] = toScreen(view, size, x1, y1)
        const [sx2, sy2] = toScreen(view, size, x2, y2)
        ctx.moveTo(sx1, sy1)
        ctx.lineTo(sx2, sy2)
      }
      ctx.stroke()
    } else if (item.kind === 'inequality2d' && typeof item.fnXY === 'function') {
      const { segments, grid, cols, rows } = sampleImplicit2d(item.fnXY, view, 84, 64)
      const op = item.cmpOp
      const match = (v) =>
        op === '<' ? v < 0 : op === '<=' ? v <= 0 : op === '>' ? v > 0 : v >= 0
      const cellW = width / cols
      const cellH = height / rows
      ctx.save()
      ctx.globalAlpha = 0.16 * alpha
      for (let j = 0; j < rows; j++) {
        for (let i = 0; i < cols; i++) {
          const idx0 = j * (cols + 1) + i
          const v = 0.25 * (grid[idx0] + grid[idx0 + 1] + grid[idx0 + cols + 1] + grid[idx0 + cols + 2])
          if (Number.isFinite(v) && match(v)) {
            const py = height - (j + 1) * cellH
            ctx.fillRect(i * cellW, py, cellW + 0.6, cellH + 0.6)
          }
        }
      }
      ctx.restore()
      // Boundary curve (dashed for strict < / >, solid for <= / >=)
      if (op === '<' || op === '>') ctx.setLineDash([6, 4])
      ctx.beginPath()
      for (const [[x1, y1], [x2, y2]] of segments) {
        const [sx1, sy1] = toScreen(view, size, x1, y1)
        const [sx2, sy2] = toScreen(view, size, x2, y2)
        ctx.moveTo(sx1, sy1)
        ctx.lineTo(sx2, sy2)
      }
      ctx.stroke()
    } else if (item.kind === 'inequality_chain' && typeof item.testXY === 'function') {
      const cols = 72
      const rows = 56
      const dx = (view.xMax - view.xMin) / cols
      const dy = (view.yMax - view.yMin) / rows
      const cellW = width / cols
      const cellH = height / rows
      ctx.save()
      ctx.globalAlpha = 0.18 * alpha
      for (let j = 0; j < rows; j++) {
        const y = view.yMin + (j + 0.5) * dy
        for (let i = 0; i < cols; i++) {
          const x = view.xMin + (i + 0.5) * dx
          if (item.testXY(x, y)) {
            ctx.fillRect(i * cellW, height - (j + 1) * cellH, cellW + 0.6, cellH + 0.6)
          }
        }
      }
      ctx.restore()
    } else if (item.kind === 'point2d' && typeof item.evalPoint === 'function') {
      const [x, y] = item.evalPoint()
      if (Number.isFinite(x) && Number.isFinite(y)) {
        const [sx, sy] = toScreen(view, size, x, y)
        ctx.beginPath()
        ctx.arc(sx, sy, 5.5, 0, Math.PI * 2)
        ctx.fill()
        ctx.lineWidth = 2
        ctx.strokeStyle = colours.labelBackground
        ctx.stroke()
      }
    } else if (item.kind === 'vector2d' && typeof item.evalPoint === 'function') {
      const [vx, vy] = item.evalPoint()
      if (Number.isFinite(vx) && Number.isFinite(vy)) {
        const [ox, oy] = toScreen(view, size, 0, 0)
        const [tx, ty] = toScreen(view, size, vx, vy)
        ctx.beginPath()
        ctx.moveTo(ox, oy)
        ctx.lineTo(tx, ty)
        ctx.stroke()
        const ang = Math.atan2(ty - oy, tx - ox)
        const head = 10
        ctx.beginPath()
        ctx.moveTo(tx, ty)
        ctx.lineTo(tx - head * Math.cos(ang - 0.45), ty - head * Math.sin(ang - 0.45))
        ctx.lineTo(tx - head * Math.cos(ang + 0.45), ty - head * Math.sin(ang + 0.45))
        ctx.closePath()
        ctx.fill()
      }
    }
    ctx.restore()
  })

  // Auto-highlighted key points (roots, intercepts, extrema, intersections)
  if (keyPoints?.length) {
    ctx.save()
    for (const kp of keyPoints) {
      const [sx, sy] = toScreen(view, size, kp.x, kp.y)
      if (sx < 4 || sx > width - 4 || sy < 4 || sy > height - 4) continue
      ctx.beginPath()
      ctx.arc(sx, sy, 3.8, 0, Math.PI * 2)
      ctx.fillStyle = colours.labelBackground
      ctx.fill()
      ctx.lineWidth = 2
      ctx.strokeStyle = curveColor(colours, kp.index ?? 0)
      ctx.stroke()
    }
    ctx.restore()
  }

  // Pass-through target challenge points (gold rings)
  if (targetPoints?.length) {
    ctx.save()
    const targetColor = colours.curves[3]
    for (const pt of targetPoints) {
      const [x, y] = pt
      const [sx, sy] = toScreen(view, size, x, y)
      ctx.beginPath()
      ctx.arc(sx, sy, 7, 0, Math.PI * 2)
      ctx.fillStyle = colours.labelBackground
      ctx.fill()
      ctx.lineWidth = 2.5
      ctx.strokeStyle = targetColor
      ctx.stroke()
      ctx.beginPath()
      ctx.arc(sx, sy, 2.5, 0, Math.PI * 2)
      ctx.fillStyle = targetColor
      ctx.fill()
    }
    ctx.restore()
  }
}

function drawChart(ctx, size, view, curves, colours, point, items = null, targetPoints = null, keyPoints = null) {
  const { width, height } = size
  ctx.clearRect(0, 0, width, height)
  // About one grid line every 90 px across and 70 px down.
  const xCount = Math.max(2, Math.round(width / 90))
  const yCount = Math.max(2, Math.round(height / 70))
  const xStep = tickStep(view.xMax - view.xMin, xCount)
  const yStep = tickStep(view.yMax - view.yMin, yCount)
  const xTicks = ticks(view.xMin, view.xMax, xCount)
  const yTicks = ticks(view.yMin, view.yMax, yCount)
  const crisp = (p) => Math.round(p) + 0.5
  const [originX, originY] = toScreen(view, size, 0, 0)

  // Grid.
  ctx.lineWidth = 1
  ctx.strokeStyle = colours.grid
  ctx.beginPath()
  for (const t of xTicks) {
    const x = crisp(toScreen(view, size, t, 0)[0])
    ctx.moveTo(x, 0)
    ctx.lineTo(x, height)
  }
  for (const t of yTicks) {
    const y = crisp(toScreen(view, size, 0, t)[1])
    ctx.moveTo(0, y)
    ctx.lineTo(width, y)
  }
  ctx.stroke()

  // Axes, where they are in view.
  ctx.strokeStyle = colours.axis
  ctx.lineWidth = 1.25
  ctx.beginPath()
  if (originY >= 0 && originY <= height) {
    ctx.moveTo(0, crisp(originY))
    ctx.lineTo(width, crisp(originY))
  }
  if (originX >= 0 && originX <= width) {
    ctx.moveTo(crisp(originX), 0)
    ctx.lineTo(crisp(originX), height)
  }
  ctx.stroke()

  if (items && items.length > 0) {
    drawRichItems(ctx, size, view, items, colours, targetPoints, keyPoints)
  } else {
    // Legacy Curves. Off-screen points are pulled in to a few chart-heights away so
    // the canvas never sees astronomically large coordinates.
    const limit = height * 4
    ctx.lineWidth = 2.25
    ctx.lineJoin = 'round'
    ctx.lineCap = 'round'
    curves.forEach((fn, index) => {
      if (typeof fn !== 'function') return
      ctx.strokeStyle = curveColor(colours, index)
      ctx.beginPath()
      for (const segment of sampleCurve(fn, view, Math.round(width))) {
        segment.forEach(([x, y], i) => {
          const [sx, sy] = toScreen(view, size, x, y)
          const clamped = Math.min(Math.max(sy, -limit), height + limit)
          if (i === 0) ctx.moveTo(sx, clamped)
          else ctx.lineTo(sx, clamped)
        })
      }
      ctx.stroke()
    })
    if (targetPoints?.length) drawRichItems(ctx, size, view, [], colours, targetPoints, [])
  }

  // Tick labels hug the axes, or the chart's edge when an axis is off-screen.
  // They sit over the curves with a halo so a crossing line never hides one.
  ctx.font = FONT
  ctx.fillStyle = colours.text
  ctx.strokeStyle = colours.labelBackground
  ctx.lineWidth = 3
  const label = (text, x, y) => {
    ctx.strokeText(text, x, y)
    ctx.fillText(text, x, y)
  }
  const labelY = Math.min(Math.max(originY + 4, 4), height - 16)
  ctx.textAlign = 'center'
  ctx.textBaseline = 'top'
  for (const t of xTicks) {
    if (Math.abs(t) < xStep / 2) continue
    const x = toScreen(view, size, t, 0)[0]
    const text = formatTick(t, xStep)
    const half = ctx.measureText(text).width / 2
    if (x - half < 2 || x + half > width - 2) continue
    label(text, x, labelY)
  }
  ctx.textBaseline = 'middle'
  const rightAligned = originX - 6 > 30
  ctx.textAlign = rightAligned ? 'right' : 'left'
  const labelX = rightAligned ? Math.min(originX - 6, width - 4) : Math.max(originX + 6, 4)
  for (const t of yTicks) {
    if (Math.abs(t) < yStep / 2) continue
    const y = toScreen(view, size, 0, t)[1]
    if (y < 8 || y > height - 8) continue
    label(formatTick(t, yStep), labelX, y)
  }
  if (originX > 10 && originX < width - 10 && originY > 0 && originY < height - 16) {
    ctx.textAlign = 'right'
    ctx.textBaseline = 'top'
    label('0', originX - 5, originY + 4)
  }

  if (point) drawReadout(ctx, size, view, colours, point, xStep, yStep)
}

function drawReadout(ctx, size, view, colours, point, xStep, yStep) {
  const [px, py] = toScreen(view, size, point.x, point.y)
  if (px < -10 || px > size.width + 10 || py < -10 || py > size.height + 10) return
  const colour = curveColor(colours, point.index)
  ctx.beginPath()
  ctx.arc(px, py, 5, 0, Math.PI * 2)
  ctx.fillStyle = colour
  ctx.fill()
  ctx.lineWidth = 2
  ctx.strokeStyle = colours.labelBackground
  ctx.stroke()

  const text = `(${formatTick(point.x, xStep / 100)}, ${formatTick(point.y, yStep / 100)})`
  ctx.font = READOUT_FONT
  const w = ctx.measureText(text).width + 16
  const h = 24
  let left = px + 10
  let top = py - h - 8
  if (left + w > size.width - 4) left = px - w - 10
  if (top < 4) top = py + 10
  left = Math.max(4, Math.min(left, size.width - w - 4))
  top = Math.max(4, Math.min(top, size.height - h - 4))
  ctx.beginPath()
  if (ctx.roundRect) ctx.roundRect(left, top, w, h, 6)
  else ctx.rect(left, top, w, h)
  ctx.fillStyle = colours.labelBackground
  ctx.fill()
  ctx.lineWidth = 1
  ctx.strokeStyle = colour
  ctx.stroke()
  ctx.fillStyle = colours.label
  ctx.textAlign = 'left'
  ctx.textBaseline = 'middle'
  ctx.fillText(text, left + 8, top + h / 2)
}

/**
 * Mounts the chart on a <canvas>.
 *
 * Options: `curves` (functions (x) => number, or null for an empty row so
 * colours stay with their row), `view` (an author-set view; otherwise the
 * chart frames itself on the first plot), `xRange` (x range for that
 * framing), `onPoint(point | null)` (called after a tap).
 *
 * Returns { setCurves, setView, reset, redraw, destroy, view, point }.
 */
export function createChart(canvas, options = {}) {
  const ctx = canvas.getContext('2d')
  const xRange = options.xRange ?? DEFAULT_X_RANGE
  let curves = []
  let items = null
  let targetPoints = null
  let showKeyPoints = true
  let cachedKeyPoints = []
  let framed = Boolean(options.view)
  let home = options.view ? { ...options.view } : frameFor([], xRange)
  let view = { ...home }
  let point = null
  let pending = 0

  canvas.style.touchAction = 'none'
  canvas.style.cursor = 'grab'

  const box = () => canvas.getBoundingClientRect()
  const sizeOf = () => {
    const r = box()
    return { width: Math.max(1, r.width), height: Math.max(1, r.height) }
  }
  const prefersDark = () =>
    typeof window.matchMedia === 'function' && window.matchMedia('(prefers-color-scheme: dark)').matches

  function redraw() {
    if (pending && typeof cancelAnimationFrame === 'function') cancelAnimationFrame(pending)
    pending = 0
    if (!ctx) return
    const size = sizeOf()
    const ratio = window.devicePixelRatio || 1
    const w = Math.round(size.width * ratio)
    const h = Math.round(size.height * ratio)
    if (canvas.width !== w) canvas.width = w
    if (canvas.height !== h) canvas.height = h
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0)
    const style = getComputedStyle(canvas)
    const colours = chartColors((name) => style.getPropertyValue(name), prefersDark())
    cachedKeyPoints = showKeyPoints && items?.length ? findKeyPoints(items, view) : []
    drawChart(ctx, size, view, curves, colours, point, items, targetPoints, cachedKeyPoints)
  }

  function schedule() {
    if (typeof requestAnimationFrame !== 'function') return redraw()
    if (!pending) pending = requestAnimationFrame(redraw)
  }

  function move(next) {
    if (!usable(next)) return
    view = next
    schedule()
  }

  // Keeps a readout on its curve as the function is edited.
  function refreshPoint() {
    if (!point) return
    const fn = curves[point.index]
    const y = typeof fn === 'function' ? evaluate(fn, point.x) : NaN
    point = Number.isNaN(y) ? null : { ...point, y }
  }

  // ── Gestures ──
  const pointers = new Map()
  let tap = null
  let pinch = null

  const local = (event) => {
    const r = box()
    return { x: event.clientX - r.left, y: event.clientY - r.top }
  }
  const spread = () => {
    const [a, b] = [...pointers.values()]
    return { distance: Math.hypot(a.x - b.x, a.y - b.y), x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 }
  }

  function onDown(event) {
    canvas.setPointerCapture?.(event.pointerId)
    const p = local(event)
    pointers.set(event.pointerId, p)
    if (pointers.size === 1) {
      tap = { ...p, time: Date.now() }
      canvas.style.cursor = 'grabbing'
    } else {
      tap = null
      if (pointers.size === 2) pinch = spread()
    }
  }

  function onMove(event) {
    const last = pointers.get(event.pointerId)
    if (!last) return
    const p = local(event)
    pointers.set(event.pointerId, p)
    const size = sizeOf()
    if (pointers.size === 1) {
      if (tap && Math.hypot(p.x - tap.x, p.y - tap.y) > TAP_SLOP) tap = null
      move(panView(view, size, p.x - last.x, p.y - last.y))
    } else if (pointers.size === 2 && pinch) {
      const now = spread()
      const panned = panView(view, size, now.x - pinch.x, now.y - pinch.y)
      move(pinch.distance > 0 ? zoomView(panned, size, now.distance / pinch.distance, now.x, now.y) : panned)
      pinch = now
    }
  }

  function onUp(event) {
    if (!pointers.has(event.pointerId)) return
    pointers.delete(event.pointerId)
    canvas.releasePointerCapture?.(event.pointerId)
    if (pointers.size < 2) pinch = null
    if (pointers.size === 0) canvas.style.cursor = 'grab'
    if (event.type === 'pointerup' && tap && pointers.size === 0 && Date.now() - tap.time < TAP_MS) {
      const p = local(event)
      const sz = sizeOf()
      // Snap to highlighted key points first if within 14 px
      let snapped = null
      let snapDist = 14
      for (const kp of cachedKeyPoints) {
        const [sx, sy] = toScreen(view, sz, kp.x, kp.y)
        const d = Math.hypot(sx - p.x, sy - p.y)
        if (d < snapDist) {
          snapDist = d
          snapped = { index: kp.index ?? 0, x: kp.x, y: kp.y, kind: kp.kind }
        }
      }
      point = snapped ?? nearestPoint(curves, view, sz, p.x, p.y)
      schedule()
      options.onPoint?.(point)
    }
    tap = null
  }

  function onWheel(event) {
    event.preventDefault()
    const size = sizeOf()
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? size.height : 1
    // Trackpad pinches arrive as ctrl+wheel with small deltas.
    const rate = event.ctrlKey ? 0.01 : 0.002
    const p = local(event)
    move(zoomView(view, size, Math.exp(-event.deltaY * unit * rate), p.x, p.y))
  }

  canvas.addEventListener('pointerdown', onDown)
  canvas.addEventListener('pointermove', onMove)
  canvas.addEventListener('pointerup', onUp)
  canvas.addEventListener('pointercancel', onUp)
  canvas.addEventListener('wheel', onWheel, { passive: false })

  // Redraw on resize and when the host swaps theme tokens or the OS scheme.
  const resize = typeof ResizeObserver === 'function' ? new ResizeObserver(() => schedule()) : null
  resize?.observe(canvas)
  const themeWatch =
    typeof MutationObserver === 'function' ? new MutationObserver(() => schedule()) : null
  themeWatch?.observe(document.documentElement, { attributes: true, attributeFilter: ['style', 'class'] })
  const scheme = typeof window.matchMedia === 'function' ? window.matchMedia('(prefers-color-scheme: dark)') : null
  scheme?.addEventListener?.('change', schedule)

  const chart = {
    /** Replaces the curves; the first curve with values frames the chart. */
    setCurves(next) {
      items = null
      curves = [...next]
      if (!framed && hasValues(curves, xRange)) {
        home = frameFor(curves, xRange)
        view = { ...home }
        framed = true
      }
      refreshPoint()
      redraw()
    },
    /** Replaces rich 2D items (explicit, polar, parametric, implicit, inequalities, integrals, points). */
    setItems(nextItems, nextTargetPoints = null) {
      items = nextItems ? [...nextItems] : null
      targetPoints = nextTargetPoints?.length ? nextTargetPoints : null
      curves = (items ?? []).map((it) => (it && !it.hidden && typeof it.fn === 'function' ? it.fn : null))
      if (!framed && hasValues(curves, xRange)) {
        home = frameFor(curves, xRange)
        view = { ...home }
        framed = true
      }
      refreshPoint()
      redraw()
    },
    setShowKeyPoints(on) {
      showKeyPoints = Boolean(on)
      redraw()
    },
    exportPng() {
      redraw()
      try {
        return canvas.toDataURL('image/png')
      } catch {
        return null
      }
    },
    /** Shows `next` and makes it the view Reset returns to. */
    setView(next) {
      home = { ...next }
      view = { ...next }
      framed = true
      redraw()
    },
    /** Returns to the default view. */
    reset() {
      view = { ...home }
      redraw()
    },
    redraw,
    destroy() {
      canvas.removeEventListener('pointerdown', onDown)
      canvas.removeEventListener('pointermove', onMove)
      canvas.removeEventListener('pointerup', onUp)
      canvas.removeEventListener('pointercancel', onUp)
      canvas.removeEventListener('wheel', onWheel)
      resize?.disconnect()
      themeWatch?.disconnect()
      scheme?.removeEventListener?.('change', schedule)
      if (pending && typeof cancelAnimationFrame === 'function') cancelAnimationFrame(pending)
    },
    get view() {
      return { ...view }
    },
    get point() {
      return point
    },
  }
  if (options.curves) chart.setCurves(options.curves)
  else redraw()
  return chart
}
