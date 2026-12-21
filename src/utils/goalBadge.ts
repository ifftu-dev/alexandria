import { folioPalette, generateAvatarSeed } from './profileAvatar'

import type { GoalBadgeChoice } from '@/types'

export const goalBadgeFamilies = ['shield', 'pennant', 'star'] as const satisfies readonly GoalBadgeChoice['family'][]

export function resolveGoalBadge(id: string, saved?: GoalBadgeChoice): GoalBadgeChoice {
  if (saved && goalBadgeFamilies.includes(saved.family) && typeof saved.seed === 'string' && saved.seed.trim()) {
    return saved
  }
  let hash = 0
  for (let i = 0; i < id.length; i++) hash = (Math.imul(hash, 31) + id.charCodeAt(i)) >>> 0
  return { family: goalBadgeFamilies[hash % goalBadgeFamilies.length]!, seed: `goal-${id}` }
}

export function generateGoalBadges(): GoalBadgeChoice[] {
  return goalBadgeFamilies.flatMap(family =>
    Array.from({ length: 3 }, () => ({ family, seed: generateAvatarSeed() })),
  )
}

function polar(radius: number, degrees: number): string {
  const angle = degrees * Math.PI / 180
  return `${(50 + radius * Math.sin(angle)).toFixed(2)} ${(50 - radius * Math.cos(angle)).toFixed(2)}`
}

export function goalBadgeArtwork({ family, seed }: GoalBadgeChoice) {
  // The same seed drives both the palette and a repeatable series of shape variations.
  let state = 2166136261
  for (let i = 0; i < seed.length; i++) state = Math.imul(state ^ seed.charCodeAt(i), 16777619)
  const range = (min: number, max: number) => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0
    return min + state % (max - min + 1)
  }
  const palette = folioPalette(seed)
  const shoulder = range(10, 17)
  const pennantSide = range(18, 24)
  const notch = range(73, 81)
  const valley = range(29, 35)
  const tip = range(41, 44)
  const scallops = Array.from({ length: 8 }, (_, i) => {
    const angle = i * 45
    return `Q ${polar(tip - 3, angle + 8)} ${polar(valley, angle + 22.5)}
      Q ${polar(tip - 3, angle + 37)} ${polar(tip, angle + 45)}`
  }).join(' ')
  const outlines = {
    shield: `M 8 ${shoulder} Q 30 ${shoulder + 1} 50 6 Q 70 ${shoulder + 1} 92 ${shoulder}
      L 90 46 Q 87 76 50 95 Q 13 76 10 46 Z`,
    pennant: `M ${pennantSide} 9 Q 50 5 ${100 - pennantSide} 9
      L ${100 - pennantSide} 92 L 50 ${notch} L ${pennantSide} 92 Z`,
    star: `M ${polar(tip, 0)} ${scallops} Z`,
  }
  return {
    outline: outlines[family],
    palette,
    sun: { cx: range(29, 71), cy: range(23, 33), r: range(8, 13) },
    peak: { x: range(32, 53), y: range(30, 41), other: range(63, 75) },
    hill: range(43, 65),
    trees: [24, 35, 67, 77].map((x, i) => ({ x: x + range(-3, 3), y: range(64, 74), scale: i % 2 ? 0.67 : 1 })),
    weave: range(15, 23),
    diamond: range(9, 14),
    rose: Array.from({ length: 8 }, (_, i) => {
      const angle = i * 45
      const point = polar(i % 2 ? range(17, 22) : range(25, 30), angle)
      return [`50 50 ${polar(8, angle - 22.5)} ${point}`, `50 50 ${point} ${polar(8, angle + 22.5)}`]
    }),
  }
}
