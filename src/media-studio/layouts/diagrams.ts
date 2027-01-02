import type { BarsPicture, ComparePicture, DecisionPicture, FormulaPicture, QuestionPicture, SchedulePicture, StepsPicture, TitlePicture } from '../model'
import { CREAM, GOLD, NAVY, SAFE_BOTTOM, WIDTH, easeInOut, type Stage } from '../stage'
import { revealAt } from '../timing'

const PANEL = 'rgba(18, 25, 51, 0.62)'
const TOP = 250

export function drawTitle(s: Stage, p: TitlePicture): void {
  const swell = s.since(0.1, 0.9)
  s.c.save()
  s.c.globalAlpha = 0.16 * swell
  s.circle(WIDTH / 2, 500, 400 * swell, s.accent)
  s.c.restore()
  s.appear(s.since(0.25, 0.8), () => s.text(p.heading, { x: 240, y: 260, w: 1440, h: 320 }, { size: 124, weight: 800, align: 'center', lineHeight: 1.1 }))
  const rule = 220 * s.since(0.8, 0.7)
  s.rect(WIDTH / 2 - rule / 2, 618, rule, 10, 5, GOLD)
  if (p.detail) s.appear(s.since(1.1), () => s.text(p.detail, { x: 320, y: 660, w: 1280, h: 150 }, { size: 52, weight: 500, align: 'center' }))
}

export function drawSteps(s: Stage, p: StepsPicture): void {
  s.heading(p.heading)
  const n = p.items.length
  const gap = 56
  const w = Math.min(440, (1680 - gap * (n - 1)) / n)
  const left = (WIDTH - (w * n + gap * (n - 1))) / 2
  p.items.forEach((item, i) => {
    const start = revealAt(s.cues, i, n, item.at)
    const slot = s.rtl ? n - 1 - i : i
    const x = left + slot * (w + gap)
    const next = p.items[i + 1]
    const current = s.time >= start && (!next || s.time < revealAt(s.cues, i + 1, n, next.at))
    if (i) {
      const reach = easeInOut((s.time - start + 0.25) / 0.45)
      const from = s.rtl ? x + w + gap : x - gap
      const dir = s.rtl ? -1 : 1
      if (reach > 0) s.line([[from + dir * 8, 545], [from + dir * (8 + (gap - 16) * reach), 545]], GOLD, 8)
    }
    s.appear(s.since(start), () => {
      s.rect(x, 330, w, 430, 34, current ? CREAM : PANEL)
      s.circle(x + w / 2, 330, 50, current ? GOLD : s.accent)
      s.text(String(i + 1), { x: x + w / 2 - 50, y: 282, w: 100, h: 100 }, { size: 50, weight: 800, color: NAVY, align: 'center' })
      const ink = current ? NAVY : CREAM
      s.text(item.label, { x: x + 28, y: 406, w: w - 56, h: item.detail ? 140 : 320 }, { size: 50, weight: 780, color: ink, align: 'center', lineHeight: 1.15 })
      if (item.detail) s.text(item.detail, { x: x + 30, y: 560, w: w - 60, h: 170 }, { size: 36, weight: 500, color: ink, align: 'center' })
    })
  })
}

export function drawCompare(s: Stage, p: ComparePicture): void {
  s.heading(p.heading)
  const row = Math.min(150, 470 / Math.max(...p.sides.map(side => side.points.length)))
  const tall = 170 + row * Math.max(...p.sides.map(side => side.points.length))
  const top = TOP + (640 - tall) / 3
  p.sides.forEach((side, i) => {
    const slot = s.rtl ? 1 - i : i
    const x = 150 + slot * 840
    const start = revealAt(s.cues, i, 2, side.at)
    s.appear(s.since(start), () => {
      s.rect(x, top, 780, tall, 38, PANEL)
      s.rect(x, top, 780, 124, 38, i ? GOLD : s.accent)
      s.rect(x, top + 70, 780, 54, 0, i ? GOLD : s.accent)
      s.text(side.title, { x: x + 40, y: top + 12, w: 700, h: 100 }, { size: 54, weight: 800, color: NAVY, align: 'center' })
      side.points.forEach((point, j) => s.appear(s.since(start + 0.3 + j * 0.35), () => {
        const y = top + 146 + row * j
        s.circle(s.rtl ? x + 722 : x + 58, y + row / 2, 11, i ? GOLD : s.accent)
        s.text(point, { x: s.rtl ? x + 44 : x + 92, y, w: 644, h: row - 8 }, { size: 42, weight: 550 })
      }, 14))
    })
  })
}

export function formatValue(value: number, prefix: string, suffix: string, language: string, short = false): string {
  return `${prefix}${new Intl.NumberFormat(prefix === '₹' && language === 'en' ? 'en-IN' : language, short ? { notation: 'compact', maximumFractionDigits: 1 } : { maximumFractionDigits: 2 }).format(value)}${suffix}`
}

export function drawBars(s: Stage, p: BarsPicture): void {
  s.heading(p.heading)
  const colors = [s.accent, GOLD, CREAM]
  const many = p.series.length > 1
  const base = 800
  const tall = many ? 400 : 460
  const max = Math.max(...p.groups.flatMap(g => g.values), 1e-9)
  if (many) {
    const natural = p.series.reduce((sum, name) => sum + s.measure(name, { size: 36, weight: 600 }) + 92, 0)
    const style = { size: Math.min(36, (36 * (1640 - 92 * p.series.length)) / Math.max(1, natural - 92 * p.series.length)), weight: 600 }
    const widths = p.series.map(name => s.measure(name, style) + 92)
    let x = (WIDTH - widths.reduce((a, b) => a + b, 0)) / 2
    p.series.forEach((name, i) => {
      s.appear(s.since(0.3), () => {
        s.rect(x, 246, 32, 32, 9, colors[i]!)
        s.text(name, { x: x + 46, y: 236, w: widths[i]! - 60, h: 52 }, { ...style, align: 'left', oneLine: true })
      }, 10)
      x += widths[i]!
    })
  }
  s.line([[190, base], [1730, base]], 'rgba(255, 250, 236, 0.5)', 4)
  const room = 1500 / p.groups.length
  const bar = Math.min(190, (room * 0.72) / p.series.length)
  p.groups.forEach((group, g) => {
    const start = revealAt(s.cues, g, p.groups.length, group.at)
    const slot = s.rtl ? p.groups.length - 1 - g : g
    const middle = 210 + room * (slot + 0.5)
    s.appear(s.since(start, 0.4), () => s.text(group.label, { x: middle - room / 2 + 10, y: base + 16, w: room - 20, h: 100 }, { size: 40, weight: 650, align: 'center' }), 10)
    group.values.forEach((value, i) => {
      const grow = easeInOut((s.time - start - 0.15 - i * 0.45) / 0.9)
      if (grow <= 0) return
      const h = Math.max(4, (value / max) * tall * grow)
      const x = middle - (bar * p.series.length) / 2 + bar * i
      s.rect(x + 8, base - h, bar - 16, h, 14, colors[i]!)
      s.rect(x + 8, base - Math.min(h, 14), bar - 16, Math.min(h, 14), 0, colors[i]!)
      s.c.save()
      s.c.globalAlpha *= grow
      s.text(formatValue(value * grow >= value ? value : Math.round(value * grow), p.prefix, p.suffix, s.language, bar < 120 && p.groups.some(g => g.values.some(v => v >= 10_000))), { x: x - 24, y: base - h - 70, w: bar + 48, h: 62 }, { size: 46, weight: 780, align: 'center', oneLine: true })
      s.c.restore()
    })
  })
}

export function drawFormula(s: Stage, p: FormulaPicture): void {
  s.heading(p.heading)
  const n = p.lines.length
  const row = Math.min(190, 640 / n)
  const top = TOP + (640 - row * n) / 2
  p.lines.forEach((line, i) => {
    const start = revealAt(s.cues, i, n, line.at)
    const last = i === n - 1
    s.appear(s.since(start), () => {
      const y = top + row * i
      s.rect(190, y + 10, 1540, row - 20, 30, last ? CREAM : PANEL)
      const ink = last ? NAVY : CREAM
      // Sums read left to right in every language.
      s.c.direction = 'ltr'
      s.text(line.left, { x: 250, y: y + 10, w: 900, h: row - 20 }, { size: 58, weight: 600, color: ink, align: 'left' })
      s.appear(s.since(start + 0.7, 0.45), () => s.text(line.right, { x: 1190, y: y + 10, w: 480, h: row - 20 }, { size: 74, weight: 820, color: last ? NAVY : GOLD, align: 'right' }), 0)
      s.c.direction = s.rtl ? 'rtl' : 'ltr'
    })
  })
}

export function drawSchedule(s: Stage, p: SchedulePicture): void {
  s.heading(p.heading)
  const end = Math.max(...p.tasks.map(t => t.start + t.length))
  const left = 520
  const width = 1230
  const row = Math.min(150, 540 / p.tasks.length)
  const axis = TOP + 20 + row * p.tasks.length
  const step = [1, 2, 5, 10, 20, 50, 100, 200, 500].find(size => end / size <= 10) ?? end
  for (let tick = 0; tick <= end + 1e-9; tick += step) {
    const x = left + (tick / end) * width
    s.appear(s.since(0.3), () => {
      s.line([[x, TOP], [x, axis]], 'rgba(255, 250, 236, 0.16)', 3)
      s.text(formatValue(tick, '', '', s.language), { x: x - 50, y: axis + 10, w: 100, h: 46 }, { size: 34, weight: 600, align: 'center' })
    }, 0)
  }
  s.appear(s.since(0.3), () => s.text(p.unit, { x: 160, y: axis + 10, w: 320, h: 46 }, { size: 34, weight: 600, align: 'right' }), 0)
  p.tasks.forEach((task, i) => {
    const start = revealAt(s.cues, i, p.tasks.length, task.at)
    const y = TOP + 14 + row * i
    s.appear(s.since(start, 0.4), () => s.text(task.label, { x: 130, y, w: 350, h: row - 16 }, { size: 44, weight: 650, align: 'right', lineHeight: 1.1 }), 12)
    const grow = easeInOut((s.time - start - 0.1) / 0.9)
    const w = (task.length / end) * width * grow
    if (grow <= 0) return
    s.rect(left + (task.start / end) * width + 4, y + 8, w - 8, row - 32, 18, task.critical ? GOLD : s.accent)
    s.appear(s.since(start + 0.8, 0.35), () => s.text(formatValue(task.length, '', '', s.language), { x: left + (task.start / end) * width + 20, y: y + 8, w: w - 40, h: row - 32 }, { size: 50, weight: 800, color: NAVY, align: 'center' }), 0)
  })
}

export function drawDecision(s: Stage, p: DecisionPicture): void {
  s.appear(s.since(0.15), () => {
    s.rect(410, 130, 1100, 200, 44, CREAM)
    s.text(p.question, { x: 460, y: 140, w: 1000, h: 180 }, { size: 58, weight: 780, color: NAVY, align: 'center', lineHeight: 1.15 })
  })
  const n = p.branches.length
  const w = n === 2 ? 700 : 520
  const gap = n === 2 ? 180 : 70
  const left = (WIDTH - w * n - gap * (n - 1)) / 2
  p.branches.forEach((branch, i) => {
    const slot = s.rtl ? n - 1 - i : i
    const x = left + slot * (w + gap)
    const middle = x + w / 2
    const start = revealAt(s.cues, i + 1, n + 1, branch.at)
    const reach = easeInOut((s.time - start + 0.2) / 0.5)
    if (reach > 0) s.line([[WIDTH / 2, 334], [WIDTH / 2 + (middle - WIDTH / 2) * reach, 334 + 176 * reach]], GOLD, 8)
    s.appear(s.since(start + 0.1), () => {
      s.rect(x, 560, w, 310, 36, PANEL)
      s.rect(middle - 130, 500, 260, 96, 48, i ? s.accent : GOLD)
      s.text(branch.answer, { x: middle - 110, y: 506, w: 220, h: 84 }, { size: 44, weight: 800, color: NAVY, align: 'center' })
      s.text(branch.outcome, { x: x + 44, y: 616, w: w - 88, h: 230 }, { size: 46, weight: 600, align: 'center' })
    })
  })
}

export function drawQuestion(s: Stage, p: QuestionPicture): void {
  const open = p.options.length === 0
  s.c.save()
  s.c.globalAlpha = 0.14
  s.text('?', { x: 560, y: 60, w: 800, h: 860 }, { size: 820, weight: 800, align: 'center', color: s.accent })
  s.c.restore()
  s.appear(s.since(0.15), () => s.text(p.prompt, { x: 220, y: open ? 280 : 100, w: 1480, h: open ? 420 : 260 }, { size: open ? 96 : 70, weight: 780, align: 'center', lineHeight: 1.15 }))
  const row = Math.min(126, (SAFE_BOTTOM - 400) / Math.max(p.options.length, 1))
  p.options.forEach((option, i) => s.appear(s.since(Math.max(0.8, revealAt(s.cues, i, p.options.length)) + 0.1), () => {
    const y = 400 + row * i
    s.rect(330, y, 1260, row - 18, 28, PANEL)
    const edge = s.rtl ? 1590 - 62 : 330 + 62
    s.circle(edge, y + (row - 18) / 2, 34, s.accent)
    s.text(String.fromCharCode(65 + i), { x: edge - 34, y: y + (row - 18) / 2 - 34, w: 68, h: 68 }, { size: 38, weight: 800, color: NAVY, align: 'center' })
    s.text(option, { x: s.rtl ? 370 : 450, y, w: 1100, h: row - 18 }, { size: 46, weight: 600 })
  }))
}
