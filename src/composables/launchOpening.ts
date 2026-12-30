/**
 * The opening: the launch mark leaves the centre of the window, travels up a
 * curve to the logo in the header, and the screen's own elements arrive around
 * it. It plays over a screen that is already usable; nothing waits for it.
 *
 * Elements take part through `data-launch`:
 *   sky     the background (with the lighthouse, on the first screen)
 *   word    the wordmark beside the logo
 *   tools   what arrives last (language, day/night, motto)
 *   part    title, lines and buttons, in reading order
 * and the logo itself carries `data-launch-target`.
 */

/** `full`: every launch onto the welcome lighthouse. `return`: the wallet picker. `reduced`: a crossfade in place. */
export type OpeningKind = 'full' | 'return' | 'reduced'

/** A stretch of the opening, in ms from its start. */
type Span = readonly [from: number, to: number]
export interface Point { x: number; y: number }
export interface Box { left: number; top: number; width: number; height: number }

export const OPENING_MS: Readonly<Record<OpeningKind, number>> = { full: 1500, return: 650, reduced: 300 }
/** How long the mark takes to fade when the screen has no logo to land on. */
const LEAVE_MS = 200
/** The launch mark's size: the native launch screens draw it at 96 points too. */
export const LAUNCH_MARK_SIZE = 96

/** Everything but the lighthouse, on the launches that show it already lit. */
const SETTLE: Readonly<Record<'return' | 'reduced', Span>> = { return: [45, 630], reduced: [0, 300] }
const FLIGHT: Readonly<Record<'full' | 'return', Span>> = { full: [145, 755], return: [15, 575] }

/** Smoothstep (3x² − 2x³), exactly, as a curve the compositor can run. */
const SMOOTH = 'cubic-bezier(0.3333, 0, 0.6667, 1)'
const SAMPLES = 40

const clamp = (value: number): number => Math.min(1, Math.max(0, value))
const smooth = (value: number): number => value * value * (3 - 2 * value)
const mix = (from: number, to: number, p: number): number => from + (to - from) * p

/** Where the mark's centre is after `p` of the flight: up first, then across. */
export function flightPoint(from: Point, to: Point, p: number): Point {
  return {
    x: mix(from.x, to.x, (38 * p + 128 * p * p) / 166),
    y: mix(from.y, to.y, (510 * p - 171 * p * p) / 339),
  }
}

/** The mark's outline and strokes as it docks: 0 is the launch mark, 1 the header logo. */
export function markShape(dock: number): { outline: string; branches: string; stroke: number } {
  const d = 2 * dock
  return {
    outline: `M32 ${6 - d} 8 ${18 - d}V${46 + d}L32 ${58 + d} 56 ${46 + d}V${18 - d}L32 ${6 - d}Z`,
    branches: `M32 ${18 - d}V${46 + d}M16 ${26 - d}l16 8 16-8`,
    stroke: 3 + dock,
  }
}

function flightFrames(from: Box, to: Box): Keyframe[] {
  const start = { x: from.left + from.width / 2, y: from.top + from.height / 2 }
  const end = { x: to.left + to.width / 2, y: to.top + to.height / 2 }
  return Array.from({ length: SAMPLES + 1 }, (_, index) => {
    const p = smooth(index / SAMPLES)
    const { x, y } = flightPoint(start, end, p)
    const scale = mix(1, to.width / from.width, p)
    return { transform: `translate(${x - from.left - from.width / 2 * scale}px, ${y - from.top - from.height / 2 * scale}px) scale(${scale})` }
  })
}

/** Frames of the beam's swing: how far it has come (0 to 1), how much it flares (0, 1, 0), and the time gone. */
function beamFrames(frame: (swing: number, flare: number, elapsed: number) => Keyframe): Keyframe[] {
  return Array.from({ length: SAMPLES + 1 }, (_, index) => {
    const swing = smooth(index / SAMPLES)
    return frame(swing, Math.sin(swing * Math.PI), index / SAMPLES)
  })
}

export interface Opening {
  /** Follow the logo after a layout change (late fonts, a resize, a scroll). */
  aim: () => void
  /** Go straight to the end. Safe to call at any time, more than once. */
  finish: () => void
}

export interface OpeningOptions {
  /** The launch mark, at rest in the centre: `LAUNCH_MARK_SIZE` square, transformed from its top left. */
  mark: HTMLElement
  /** The glow that blooms behind the mark. */
  aura: HTMLElement
  /** Reduced motion was asked for. */
  reduced: boolean
  /** Runs once, when the opening ends or is cut short. */
  onEnd: () => void
}

function visibleBox(element: Element | null): Box | null {
  const box = element?.getBoundingClientRect()
  if (!box || box.width === 0 || box.height === 0 || box.bottom < 0 || box.top >= innerHeight) return null
  return box
}

/** Plays the opening onto the screen that is up now. */
export function playOpening({ mark, aura, reduced, onEnd }: OpeningOptions): Opening {
  const animations: Animation[] = []
  let frame = 0
  let fallback: ReturnType<typeof setTimeout> | undefined
  let ended = false
  let aim = (): void => {}
  const target = document.querySelector<SVGElement>('[data-launch-target]')

  function finish(): void {
    if (ended) return
    ended = true
    cancelAnimationFrame(frame)
    clearTimeout(fallback)
    for (const animation of animations) animation.cancel()
    target?.removeAttribute('data-launch-arriving')
    onEnd()
  }
  function run(element: Element, frames: Keyframe[], [from, to]: Span, easing = SMOOTH): Animation {
    const animation = element.animate(frames, { delay: from, duration: to - from, easing, fill: 'both' })
    animations.push(animation)
    return animation
  }
  const arrive = (element: Element, span: Span, from = 'none') =>
    run(element, [{ opacity: 0, transform: from }, { opacity: getComputedStyle(element).opacity, transform: 'none' }], span)
  const all = (name: string) => [...document.querySelectorAll<HTMLElement>(`[data-launch="${name}"]`)]

  if (typeof mark.animate !== 'function') {
    finish()
    return { aim, finish }
  }

  const home = visibleBox(target)
  let length: number
  if (!target || !home) {
    // A lock screen or a page without the logo: the mark only lets go.
    length = LEAVE_MS
    run(mark, [{ opacity: 1 }, { opacity: 0 }], [0, LEAVE_MS])
  } else {
    // This scene has had its entrance: its own beam sweep must not follow.
    const scene = document.querySelector<HTMLElement>('[data-launch="sky"] .scene')
    scene?.setAttribute('data-launched', '')
    const kind: OpeningKind = reduced ? 'reduced' : scene ? 'full' : 'return'
    length = OPENING_MS[kind]

    if (kind === 'reduced') {
      run(mark, [{ opacity: 1 }, { opacity: 0 }], SETTLE.reduced)
      arrive(target, SETTLE.reduced)
    } else {
      fly(mark, target, home, FLIGHT[kind])
    }
    if (kind === 'full' && scene) {
      welcome(scene)
    } else {
      const span = SETTLE[kind === 'reduced' ? 'reduced' : 'return']
      for (const name of ['sky', 'tools', 'part']) for (const element of all(name)) arrive(element, span)
      for (const element of all('word')) arrive(element, span, kind === 'reduced' ? 'none' : 'translateX(-9px)')
    }
  }

  /** The mark's flight, landing on the logo wherever that is by then. */
  function fly(element: HTMLElement, logo: SVGElement, box: Box, span: Span): void {
    const start = element.getBoundingClientRect()
    const time = ([from, to]: Span): Span => [mix(...span, from), mix(...span, to)]
    const flight = run(element, flightFrames(start, box), span, 'linear')
    // The colour turns while the sky arrives behind the mark.
    run(element, [{ color: getComputedStyle(element).color }, { color: getComputedStyle(logo).color }], time([0.23, 0.54]))
    logo.setAttribute('data-launch-arriving', '')

    const svg = element.querySelector('svg')
    const [outline, branches] = element.querySelectorAll('path')
    const draw = (): void => {
      const p = smooth(clamp((Number(flight.currentTime ?? 0) - span[0]) / (span[1] - span[0])))
      const shape = markShape(smooth(clamp((p - 0.66) / 0.34)))
      outline?.setAttribute('d', shape.outline)
      branches?.setAttribute('d', shape.branches)
      svg?.setAttribute('stroke-width', String(shape.stroke))
      // The logo has square ends; the mark takes them once too small to show it.
      const squared = p > 0.95
      svg?.setAttribute('stroke-linecap', squared ? 'butt' : 'round')
      svg?.setAttribute('stroke-linejoin', squared ? 'miter' : 'round')
      if (p < 1) frame = requestAnimationFrame(draw)
    }
    draw()
    aim = () => {
      if (ended) return
      const moved = visibleBox(logo)
      if (!moved) finish()
      else if (flight.effect instanceof KeyframeEffect) flight.effect.setKeyframes(flightFrames(start, moved))
    }
  }

  /** The welcome: the sky, the lighthouse and its light, then the words. */
  function welcome(scene: HTMLElement): void {
    run(aura, [{ opacity: 0, easing: SMOOTH }, { opacity: 1, offset: 240 / 620, easing: SMOOTH }, { opacity: 0 }], [0, 620], 'linear')
    run(aura, [{ transform: 'scale(0.48)' }, { transform: 'scale(2.03)' }], [0, 640])
    for (const element of all('sky')) arrive(element, [170, 735])

    for (const element of scene.querySelectorAll('.scene__tower')) arrive(element, [455, 895], 'translateY(54px)')
    scene.querySelectorAll('.scene__window').forEach((element, i) => arrive(element, [485 + i * 52, 655 + i * 52]))
    for (const element of scene.querySelectorAll('.scene__lamp')) arrive(element, [655, 810])
    scene.querySelectorAll('.scene__halos circle').forEach((element, i) =>
      arrive(element, [610 + i * 43, 1130 + i * 78], 'scale(0.48)'))
    const swing: Span = [740, 1460]
    for (const element of scene.querySelectorAll('.scene__glow')) {
      run(element, [{ opacity: 0 }, { opacity: getComputedStyle(element).opacity }], [630, 925])
      run(element, beamFrames((_, flare) => ({ transform: `scale(${1 + 0.8 * flare})` })), swing, 'linear')
    }
    for (const element of scene.querySelectorAll('.scene__beam')) {
      const lit = Number(getComputedStyle(element).opacity)
      run(element, beamFrames((p, flare, elapsed) => ({
        opacity: Math.min(1, lit * (1 + 0.46 * flare)) * smooth(clamp(elapsed * (swing[1] - swing[0]) / 180)),
        transform: `rotate(${-31 * (1 - p) + 6 * flare}deg)`,
      })), swing, 'linear')
    }

    for (const element of all('word')) arrive(element, [675, 975], 'translateX(-9px)')
    for (const element of all('tools')) arrive(element, [900, 1270])
    all('part').forEach((element, i) => {
      // The fifth element on arrives with the fourth, so the opening keeps its length.
      const j = Math.min(i, 3)
      arrive(element, [765 + j * 83, 1200 + j * 95], 'translateY(18px)')
    })
  }

  fallback = setTimeout(finish, length + 600)
  void Promise.all(animations.map(animation => animation.finished)).then(finish, () => { /* Cut short. */ })
  return { aim: () => aim(), finish }
}
