import type { CoverPaletteId } from '@/utils/courseCover'
import { CREAM, GOLD, HEIGHT, NAVY, WIDTH, Stage, type Canvas2D } from './stage'

export const END_CARD_SECONDS = 5
/** The opening notice stays up this long, so a learner knows from the first frame. */
export const NOTICE_SECONDS = 5

/** Words for the notice and end card, already in the video's language. */
export interface CreditText {
  /** Empty when no AI was used. */
  notice: string
  heading: string
  lines: { label: string, value: string }[]
}

export function drawNotice(c: Canvas2D, palette: CoverPaletteId, language: string, text: string, time: number): void {
  if (!text || time >= NOTICE_SECONDS) return
  const s = new Stage(c, palette, language, time, NOTICE_SECONDS, [])
  c.save()
  c.globalAlpha = Math.min(1, (NOTICE_SECONDS - time) / 0.5)
  const style = { size: 34, weight: 700, color: NAVY, align: 'center' as const }
  const w = Math.min(900, s.measure(text, style) + 64)
  const x = s.rtl ? 40 : WIDTH - 40 - w
  s.rect(x, 36, w, 66, 33, CREAM)
  s.text(text, { x: x + 28, y: 36, w: w - 56, h: 66 }, style)
  c.restore()
}

export function drawEndCard(c: Canvas2D, palette: CoverPaletteId, language: string, credit: CreditText, time: number): void {
  const s = new Stage(c, palette, language, time, END_CARD_SECONDS, [])
  c.save()
  s.backdrop()
  s.appear(s.since(0), () => s.text(credit.heading, { x: 160, y: 110, w: 1600, h: 120 }, { size: 72, weight: 780, align: 'center' }))
  const row = Math.min(118, 620 / credit.lines.length)
  credit.lines.forEach((line, i) => s.appear(s.since(0.15 + i * 0.1), () => {
    const y = 270 + row * i
    const [label, value] = s.rtl ? [1260, 200] : [200, 700]
    s.text(line.label, { x: label, y, w: 460, h: row - 12 }, { size: 42, weight: 700, color: GOLD })
    s.text(line.value, { x: value, y, w: 1020, h: row - 12 }, { size: 42, weight: 550, lineHeight: 1.18 })
    s.rect(200, y + row - 7, 1520, 2, 0, 'rgba(255, 250, 236, 0.18)')
  }, 14))
  c.globalAlpha = Math.max(0, Math.min(1, (time - END_CARD_SECONDS + 0.5) / 0.5))
  c.fillStyle = NAVY
  c.fillRect(0, 0, WIDTH, HEIGHT)
  c.restore()
}
