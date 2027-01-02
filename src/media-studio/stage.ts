import { COVER_PALETTES, type CoverPaletteId } from '@/utils/courseCover'

export const WIDTH = 1920
export const HEIGHT = 1080
/** The bottom strip stays clear of content so captions never cover it. */
export const SAFE_BOTTOM = 930

export const CREAM = '#fffaec'
export const GOLD = '#ffda91'
export const NAVY = '#121933'

export type Canvas2D = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D

export interface TextStyle {
  size: number
  weight?: number
  color?: string
  align?: 'left' | 'center' | 'right'
  lineHeight?: number
  /** Shrink to fit on one line; for numbers, which must not be split. */
  oneLine?: boolean
}
export interface Box { x: number, y: number, w: number, h: number }

export const clamp01 = (value: number) => Math.min(1, Math.max(0, value))
export const easeOut = (t: number) => 1 - (1 - clamp01(t)) ** 3
export const easeInOut = (t: number) => { const x = clamp01(t); return x < 0.5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2 }
export const lerp = (from: number, to: number, t: number) => from + (to - from) * t

const FONTS = "Inter, 'Noto Sans SC', 'Noto Sans Devanagari', 'Noto Sans Bengali', 'Noto Sans Telugu', 'Noto Sans Arabic', system-ui, sans-serif"

/** One frame's drawing surface: the canvas, the colours, and the scene's clock. */
export class Stage {
  readonly background: string
  readonly accent: string
  readonly rtl: boolean

  readonly c: Canvas2D
  readonly language: string
  /** Seconds since the scene began. */
  readonly time: number
  readonly duration: number
  readonly cues: readonly number[]

  constructor(c: Canvas2D, palette: CoverPaletteId, language: string, time: number, duration: number, cues: readonly number[]) {
    this.c = c
    this.language = language
    this.time = time
    this.duration = duration
    this.cues = cues
    this.background = COVER_PALETTES[palette].background
    this.accent = COVER_PALETTES[palette].accent
    this.rtl = /^(ar|ur|fa|he)\b/u.test(language)
    c.direction = this.rtl ? 'rtl' : 'ltr'
  }

  /** 0 before `start`, easing to 1 over `length` seconds. */
  since(start: number, length = 0.6): number {
    return easeOut((this.time - start) / length)
  }

  /** Runs `draw` faded in and lifted into place by `amount`. */
  appear(amount: number, draw: () => void, rise = 36): void {
    if (amount <= 0) return
    this.c.save()
    this.c.globalAlpha *= amount
    this.c.translate(0, (1 - amount) * rise)
    draw()
    this.c.restore()
  }

  rect(x: number, y: number, w: number, h: number, radius: number, fill: string): void {
    if (w <= 0 || h <= 0) return
    this.c.beginPath()
    this.c.roundRect(x, y, w, h, Math.min(radius, w / 2, h / 2))
    this.c.fillStyle = fill
    this.c.fill()
  }

  circle(x: number, y: number, r: number, fill: string): void {
    this.c.beginPath()
    this.c.arc(x, y, Math.max(0, r), 0, Math.PI * 2)
    this.c.fillStyle = fill
    this.c.fill()
  }

  shape(path: string, fill: string): void {
    this.c.fillStyle = fill
    this.c.fill(new Path2D(path))
  }

  line(points: [number, number][], color: string, width: number, dash: number[] = []): void {
    this.c.save()
    this.c.beginPath()
    points.forEach(([x, y], i) => (i ? this.c.lineTo(x, y) : this.c.moveTo(x, y)))
    this.c.lineCap = this.c.lineJoin = 'round'
    this.c.strokeStyle = color
    this.c.lineWidth = width
    this.c.setLineDash(dash)
    this.c.stroke()
    this.c.restore()
  }

  font(style: TextStyle): void {
    this.c.font = `${style.weight ?? 500} ${style.size}px ${FONTS}`
  }

  measure(text: string, style: TextStyle): number {
    this.font(style)
    return this.c.measureText(text).width
  }

  wrap(text: string, style: TextStyle, width: number): string[] {
    const lines: string[] = []
    let line = ''
    for (const { segment } of new Intl.Segmenter(this.language, { granularity: 'word' }).segment(text)) {
      const joinsPrevious = /^[\p{P}\p{Sc}]/u.test(segment)
      if (line.trim() && !joinsPrevious && this.measure((line + segment).trimEnd(), style) > width) {
        lines.push(line.trimEnd())
        line = ''
      }
      line = line ? line + segment : segment.trimStart()
    }
    if (line.trim()) lines.push(line.trimEnd())
    return lines
  }

  /** The largest size up to `style.size` whose wrapped lines fit the box. */
  fit(text: string, style: TextStyle, w: number, h: number): { style: TextStyle, lines: string[], height: number } {
    for (let size = style.size; ; size -= 2) {
      const sized = { ...style, size }
      const lines = style.oneLine ? [text] : this.wrap(text, sized, w)
      const height = lines.length * size * (style.lineHeight ?? 1.25)
      const widest = Math.max(0, ...lines.map(line => this.measure(line, sized)))
      if ((height <= h && widest <= w) || size <= 20) return { style: sized, lines: this.balance(text, sized, lines, widest), height }
    }
  }

  /** Evens out line lengths, so a last word is not left alone. */
  private balance(text: string, style: TextStyle, lines: string[], widest: number): string[] {
    let best = lines
    for (let step = 1; lines.length > 1 && step <= 8; step++) {
      const next = this.wrap(text, style, widest * (1 - step * 0.06))
      if (next.length !== lines.length) break
      best = next
    }
    return best
  }

  /** Draws text fitted to a box and centred vertically in it; returns the height used. */
  text(text: string, box: Box, style: TextStyle): number {
    if (!text) return 0
    const fitted = this.fit(text, style, box.w, box.h)
    const step = fitted.style.size * (style.lineHeight ?? 1.25)
    this.font(fitted.style)
    this.c.fillStyle = style.color ?? CREAM
    this.c.textBaseline = 'middle'
    const align = style.align ?? (this.rtl ? 'right' : 'left')
    this.c.textAlign = align
    const x = align === 'center' ? box.x + box.w / 2 : align === 'right' ? box.x + box.w : box.x
    const top = box.y + (box.h - fitted.height) / 2
    fitted.lines.forEach((line, i) => this.c.fillText(line, x, top + step * (i + 0.5)))
    return fitted.height
  }

  /** The cover language: solid colour, faint halos, edge stars and a navy wave. */
  backdrop(): void {
    const { c, time } = this
    c.fillStyle = this.background
    c.fillRect(0, 0, WIDTH, HEIGHT)
    for (const [r, alpha] of [[760, 0.035], [560, 0.04], [360, 0.045]] as const) {
      c.globalAlpha = alpha
      this.circle(WIDTH / 2 + Math.sin(time / 9) * 24, 500 + Math.cos(time / 11) * 16, r, CREAM)
    }
    for (let i = 0; i < 14; i++) {
      c.globalAlpha = 0.28 + 0.24 * Math.sin(time * 0.9 + i * 1.7)
      const x = i % 2 ? WIDTH - 40 - ((i * 53) % 190) : 40 + ((i * 71) % 190)
      this.circle(x, 70 + ((i * 167) % 760), i % 3 ? 4 : 6, CREAM)
    }
    c.globalAlpha = 1
    const sway = Math.sin(time / 5) * 10
    this.shape(`M0 ${1000 + sway}C420 ${930 - sway} 760 ${1050 + sway} 1120 ${990 - sway}S1680 ${960 + sway} 1920 ${1010 - sway}V1080H0Z`, NAVY)
  }

  heading(text: string): void {
    this.appear(this.since(0.1), () => this.text(text, { x: 160, y: 84, w: 1600, h: 130 }, { size: 66, weight: 750, align: 'center', lineHeight: 1.12 }))
  }
}
