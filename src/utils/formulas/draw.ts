import { formulaAt } from './find'

type Engine = typeof import('./engine')
let engine: Engine | null = null
let loading: Promise<Engine> | null = null

/** WebViews older than Chromium 109 have no MathML; there the source stays. */
const canDraw = () => typeof MathMLElement !== 'undefined'

/** Text from strangers is drawn too, so one message cannot ask for endless work. */
const MAX_FORMULAS = 500
/** Macros can grow without end, and a formula this short never needs its own. */
const DEFINES = /\\(?:[gex]?def|let|futurelet|global|long|(?:re)?newcommand|providecommand)(?![a-zA-Z])/

/**
 * Draws every formula marked in `root`. The first call loads the engine, so
 * the source shows until then; a formula that cannot be drawn stays as written.
 */
export async function drawFormulas(root: ParentNode): Promise<void> {
  const waiting = [...root.querySelectorAll<HTMLElement>('[data-formula]:not([data-drawn])')].slice(0, MAX_FORMULAS)
  if (!waiting.length || !canDraw()) return
  if (!engine) {
    try {
      engine = await (loading ??= import('./engine'))
    } catch {
      loading = null
      return
    }
  }
  for (const span of waiting) {
    const source = span.textContent ?? ''
    const formula = DEFINES.test(source) ? null : formulaAt(source)
    span.dataset.drawn = formula && engine.draw(span, formula.tex, span.dataset.formula === 'block') ? 'true' : 'false'
  }
}
