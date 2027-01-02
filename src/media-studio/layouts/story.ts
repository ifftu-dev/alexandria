import type { StoryPicture } from '../model'
import { CREAM, GOLD, HEIGHT, NAVY, WIDTH, type Stage } from '../stage'
import { revealAt } from '../timing'
import { drawPerson } from './people'

const GROUND = 905

function weather(s: Stage, kind: StoryPicture['weather']): void {
  const { c, time } = s
  c.save()
  if (kind === 'snow') {
    for (let i = 0; i < 90; i++) {
      const depth = 0.4 + ((i * 37) % 60) / 100
      const y = ((i * 131) % 1000 + time * 95 * depth) % 1000
      c.globalAlpha = 0.35 + depth * 0.5
      s.circle(((i * 211) % WIDTH) + Math.sin(time * 0.8 + i) * 26, y, 3 + depth * 5, CREAM)
    }
  }
  else if (kind === 'rain') {
    c.globalAlpha = 0.35
    for (let i = 0; i < 90; i++) {
      const y = ((i * 131) % 1040 + time * 900) % 1040
      const x = (i * 211) % WIDTH
      s.line([[x, y], [x - 9, y + 34]], CREAM, 3)
    }
  }
  else {
    const glow = 1 + Math.sin(time * 0.9) * 0.03
    c.globalAlpha = 0.16
    s.circle(1660, 210, 132 * glow, GOLD)
    c.globalAlpha = 1
    s.circle(1660, 210, 82, GOLD)
  }
  c.restore()
}

function shop(s: Stage, sign: string, snow: boolean): void {
  const { c, time } = s
  const [x, y, w] = [180, 300, 800]
  s.rect(x, y, w, GROUND - y, 18, '#f3e6cf')
  s.rect(x - 24, y - 26, w + 48, 46, 14, NAVY)
  if (snow) s.shape(`M${x - 24} ${y - 22}q20-34 90-30t160-4t190 6t170-4t190 2q40 4 48 30Z`, CREAM)
  for (let i = 0; i < 8; i++) {
    const stripe = (w + 20) / 8
    s.shape(`M${x - 10 + i * stripe} ${y + 130}h${stripe}v56a${stripe / 2} 34 0 0 1-${stripe} 0Z`, i % 2 ? CREAM : s.accent)
  }
  s.rect(x + 54, y + 250, 400, 250, 14, '#284b62')
  c.globalAlpha *= 0.55
  s.rect(x + 54, y + 250, 400, 250, 14, GOLD)
  c.globalAlpha /= 0.55
  // Teapot on the sill, with steam.
  const [px, py] = [x + 250, y + 500]
  s.shape(`M${px - 74} ${py - 62}C${px - 70} ${py - 128} ${px + 70} ${py - 128} ${px + 74} ${py - 62}C${px + 76} ${py - 14} ${px + 46} ${py} ${px} ${py}S${px - 76} ${py - 14} ${px - 74} ${py - 62}ZM${px + 62} ${py - 52}L${px + 118} ${py - 102}L${px + 126} ${py - 88}L${px + 76} ${py - 20}Z`, '#b04a3a')
  s.circle(px, py - 122, 12, '#b04a3a')
  for (const i of [0, 1, 2]) {
    const phase = (time * 0.45 + i / 3) % 1
    c.save()
    c.globalAlpha *= Math.sin(phase * Math.PI) * 0.75
    s.circle(px + 124 + Math.sin(phase * 7 + i) * 12, py - 106 - phase * 100, 10 + phase * 15, CREAM)
    c.restore()
  }
  s.rect(x + 24, y + 500, 460, 22, 8, '#7d5236')
  s.rect(x + 536, y + 232, 208, GROUND - y - 232, 14, '#7d5236')
  s.rect(x + 566, y + 264, 148, 170, 10, '#f7dc9c')
  s.circle(x + 716, y + 478, 11, GOLD)
  if (sign) s.text(sign, { x: x + 40, y: y + 34, w: w - 80, h: 84 }, { size: 62, weight: 800, color: NAVY, align: 'center' })
}

function office(s: Stage, sign: string): void {
  const { time } = s
  s.rect(160, 250, 860, 470, 26, NAVY)
  s.rect(182, 272, 816, 426, 14, '#f4f6ff')
  if (sign) s.text(sign, { x: 226, y: 296, w: 728, h: 100 }, { size: 58, weight: 800, color: NAVY, align: 'center' })
  const heights = [90, 150, 118, 196, 168]
  heights.forEach((h, i) => {
    const grown = h * s.since(0.5 + i * 0.12, 0.8)
    s.rect(300 + i * 124, 668 - grown, 76, grown, 10, i === 3 ? s.accent : '#c9cff0')
  })
  s.rect(560, 720, 60, 70, 0, NAVY)
  s.rect(120, 782, 940, 30, 12, '#a86f48')
  s.rect(170, 812, 34, GROUND - 812, 6, '#84543a')
  s.rect(976, 812, 34, GROUND - 812, 6, '#84543a')
  s.rect(860, 730, 62, 54, 12, CREAM)
  s.c.save()
  s.c.globalAlpha *= 0.35 + Math.sin(time * 2) * 0.1
  s.circle(892 + Math.sin(time) * 5, 704, 11, CREAM)
  s.c.restore()
}

function bubble(s: Stage, words: string, x: number, headY: number): void {
  const style = { size: 42, weight: 650, color: NAVY, align: 'center' as const, lineHeight: 1.22 }
  const fitted = s.fit(words, style, 470, 170)
  const w = Math.max(200, ...fitted.lines.map(line => s.measure(line, fitted.style))) + 76
  const h = fitted.height + 54
  const left = Math.min(WIDTH - 70 - w, Math.max(70, x - w / 2))
  const top = Math.max(56, headY - h - 44)
  s.rect(left, top, w, h, 34, CREAM)
  s.shape(`M${x - 20} ${top + h - 3}h48l-18 38Z`, CREAM)
  s.text(words, { x: left + 38, y: top + 27, w: w - 76, h: fitted.height + 1 }, { ...style, size: fitted.style.size })
}

export function drawStory(s: Stage, picture: StoryPicture): void {
  const { c } = s
  const indoors = picture.place === 'office'
  if (!indoors && picture.weather !== 'snow') weather(s, picture.weather)
  c.save()
  s.rect(-20, GROUND, WIDTH + 40, HEIGHT - GROUND + 20, 0, picture.weather === 'snow' && !indoors ? '#e9eefb' : NAVY)
  // A slow push keeps a still setting alive.
  const push = 1 + 0.03 * (s.time / Math.max(s.duration, 1))
  c.translate(WIDTH / 2, GROUND)
  c.scale(push, push)
  c.translate(-WIDTH / 2, -GROUND)
  if (picture.place === 'shop') shop(s, picture.sign, picture.weather === 'snow')
  if (indoors) office(s, picture.sign)
  const room = picture.place === 'plain' ? { from: 360, to: 1560 } : { from: 1190, to: 1680 }
  const count = picture.people.length
  const label = count === 1 ? 420 : Math.min(420, (room.to - room.from) / (count - 1) - 24)
  const scale = count > 2 && picture.place !== 'plain' ? 0.84 : 1.04
  const speakers = picture.people.filter(person => person.says)
  const starts = speakers.map((person, i) => revealAt(s.cues, i, speakers.length, person.at) + 0.1)
  const people = picture.people.map((person, i) => {
    const x = count === 1 ? (room.from + room.to) / 2 : room.from + ((room.to - room.from) * i) / (count - 1)
    const turn = speakers.indexOf(person)
    const from = starts[turn] ?? Infinity
    // One bubble at a time: it goes when someone else starts to speak.
    const until = Math.min(s.duration + 1, ...starts.filter(start => start > from))
    return { person, x, from, until }
  })
  people.forEach(({ person, x, from, until }, i) => s.appear(s.since(0.15 + i * 0.15), () => {
    const facing = x > WIDTH / 2 && i === count - 1 ? -1 : 1
    const talking = s.time > from && s.time < Math.min(until, from + 3.2)
    drawPerson(s, person, x, GROUND + 22, scale, facing, i + 1, talking)
    s.text(person.name, { x: x - label / 2, y: GROUND + 34, w: label, h: 46 }, { size: 32, weight: 700, color: picture.weather === 'snow' && !indoors ? NAVY : CREAM, align: 'center' })
  }, 50))
  for (const { person, x, from, until } of people) {
    if (person.says) s.appear(s.since(from, 0.35) - s.since(until - 0.25, 0.25), () => bubble(s, person.says!, x, GROUND - 560 * scale), 18)
  }
  c.restore()
  if (!indoors && picture.weather === 'snow') weather(s, 'snow')
}
