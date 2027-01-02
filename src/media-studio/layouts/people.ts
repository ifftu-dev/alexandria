import type { Person } from '../model'
import { NAVY, type Stage } from '../stage'

interface Look { skin: string, hair: string, top: string, legs: string, style: 'bun' | 'short' | 'long' | 'curls' | 'scarf' | 'bald', glasses?: boolean, beard?: boolean }

const LOOK: Record<Person['look'], Look> = {
  a: { skin: '#c98b62', hair: '#2b1d1a', top: '#f59f72', legs: '#2f3558', style: 'bun' },
  b: { skin: '#8d5a3c', hair: '#1d1716', top: '#55c6b5', legs: '#3a3348', style: 'short', beard: true },
  c: { skin: '#f0c5a0', hair: '#7a4426', top: '#999dfb', legs: '#28384f', style: 'long', glasses: true },
  d: { skin: '#6f4630', hair: '#17110f', top: '#ffda91', legs: '#374063', style: 'curls' },
  e: { skin: '#dba47a', hair: '#713a59', top: '#72b8f9', legs: '#33304d', style: 'scarf' },
  f: { skin: '#e7b38d', hair: '#8c8f9c', top: '#e892a1', legs: '#2c3a4d', style: 'bald', glasses: true },
}

/** A garment's colour in shadow. */
function shade(hex: string): string {
  const mix = (from: number) => Math.round(parseInt(hex.slice(from, from + 2), 16) * 0.84 + 4)
  return `rgb(${mix(1)}, ${mix(3)}, ${mix(5)})`
}

/** Draws a standing person, feet at (x, y), about 560 units tall at scale 1. */
export function drawPerson(s: Stage, person: Person, x: number, y: number, scale: number, facing: 1 | -1, seed: number, talking: boolean): void {
  const { c, time } = s
  const look = LOOK[person.look]
  const breath = Math.sin(time * 1.9 + seed * 2) * 3
  const sway = Math.sin(time * 0.8 + seed) * 0.012
  const blink = (time + seed * 1.37) % 3.7 < 0.13 ? 0.1 : 1
  const limb = (points: [number, number][], color: string, width: number) => {
    c.beginPath()
    c.moveTo(...points[0]!)
    c.quadraticCurveTo(...points[1]!, ...points[2]!)
    c.lineCap = 'round'
    c.lineWidth = width
    c.strokeStyle = color
    c.stroke()
  }
  c.save()
  c.translate(x, y)
  c.scale(scale * facing, scale)
  c.globalAlpha *= 0.25
  c.beginPath()
  c.ellipse(0, 4, 104, 15, 0, 0, Math.PI * 2)
  c.fillStyle = '#000'
  c.fill()
  c.globalAlpha /= 0.25
  limb([[-29, -205], [-33, -100], [-35, -14]], look.legs, 47)
  limb([[29, -205], [33, -100], [37, -14]], look.legs, 47)
  s.rect(-66, -20, 56, 24, 12, NAVY)
  s.rect(14, -20, 56, 24, 12, NAVY)
  c.rotate(sway)
  c.translate(0, breath)

  const lift = talking ? Math.sin(time * 3.1) * 16 : 0
  const back: [number, number][] = [[-66, -366], [-118, -296], [-92, -214]]
  limb(back, shade(look.top), 36)
  s.circle(-92, -210, 20, look.skin)
  if (look.style === 'long') s.shape('M-76-470C-92-548-46-580 0-580S92-548 78-470L84-388C56-366-54-366-84-388Z', look.hair)
  if (look.style === 'scarf') s.shape('M-78-466C-88-556-44-584 2-584S88-550 78-466L70-380C40-352-44-352-74-380Z', look.hair)
  s.shape('M-80-344C-80-394-46-410 0-410S80-394 80-344L66-190C36-178-36-178-66-190Z', look.top)
  s.rect(-21, -436, 42, 46, 18, look.skin)

  s.circle(0, -490, 68, look.skin)
  if (look.style === 'bun') {
    s.circle(-34, -566, 32, look.hair)
    s.shape('M-72-484C-80-554-38-572 2-570S78-546 71-486C52-516 20-530-10-530S-58-516-72-484Z', look.hair)
  }
  if (look.style === 'short') s.shape('M-70-490C-80-556-36-576 4-574S80-548 70-490C62-522 44-532 6-532S-60-524-70-490Z', look.hair)
  if (look.style === 'long') s.shape('M-71-474C-78-556-36-570 4-570S80-550 71-472C62-510 40-532 14-538C-14-510-46-500-71-474Z', look.hair)
  if (look.style === 'curls') for (const [hx, hy, r] of [[-56, -528, 28], [-26, -556, 30], [12, -562, 31], [46, -542, 29], [66, -508, 21], [-70, -498, 19]] as const) s.circle(hx, hy, r, look.hair)
  if (look.style === 'scarf') s.shape('M-71-476C-78-556-36-572 4-572S80-554 71-474C64-514 40-532 4-532S-62-514-71-476Z', look.hair)
  if (look.style === 'bald') s.shape('M-70-478C-76-498-74-512-68-524C-62-506-60-496-58-474ZM70-478C76-498 74-512 68-524C62-506 60-496 58-474Z', look.hair)
  if (look.beard) s.shape('M-60-478C-58-412-26-406 0-406S58-412 60-478C44-450 30-448 4-450S-44-450-60-478Z', look.hair)

  // Eyes sit a little forward, so a person faces whoever they speak to.
  for (const ex of [-14, 34]) {
    c.beginPath()
    c.ellipse(ex, -492, 6.5, 8.5 * blink, 0, 0, Math.PI * 2)
    c.fillStyle = NAVY
    c.fill()
    const tilt = person.mood === 'worried' ? 7 : person.mood === 'puzzled' && ex > 0 ? -9 : 0
    const inner = ex < 10 ? 1 : -1
    s.line([[ex - 11, -514 - (inner > 0 ? 0 : tilt)], [ex + 11, -514 - (inner > 0 ? tilt : 0)]], look.style === 'bald' ? look.hair : '#2b1d1a', 5)
  }
  if (look.glasses) {
    c.strokeStyle = NAVY
    c.lineWidth = 4
    for (const ex of [-14, 34]) { c.beginPath(); c.arc(ex, -492, 19, 0, Math.PI * 2); c.stroke() }
  }
  const open = talking ? 5 + Math.abs(Math.sin(time * 9 + seed)) * 9 : 0
  const curve = person.mood === 'happy' ? 15 : person.mood === 'worried' ? -9 : person.mood === 'puzzled' ? -2 : 7
  c.beginPath()
  if (open) { c.ellipse(11, -455, 13, open, 0, 0, Math.PI * 2); c.fillStyle = '#7b2f35'; c.fill() }
  else { c.moveTo(-5, -457); c.quadraticCurveTo(11, -457 + curve, 27, -457); c.lineWidth = 5; c.strokeStyle = look.beard ? '#f3d9c4' : '#7b2f35'; c.stroke() }

  const hand: [number, number] = talking ? [146, -350 + lift] : person.mood === 'puzzled' ? [48, -424] : [92, -214]
  limb([[66, -366], talking ? [118, -262] : person.mood === 'puzzled' ? [136, -282] : [118, -296], hand], shade(look.top), 36)
  s.circle(hand[0], hand[1], 20, look.skin)
  c.restore()
}
