import type { Avatar } from '@/types'

export type FolioAspect = 'square' | 'card' | 'banner'

export interface FolioPalette {
  darkBase: string
  mid1: string
  mid2: string
  glow: string
  accent: string
}

export type FolioShape =
  | { kind: 'rect'; x: number; y: number; width: number; height: number; fill: string; opacity?: number; rx?: number }
  | { kind: 'circle'; cx: number; cy: number; r: number; fill?: string; stroke?: string; strokeWidth?: number; opacity?: number; strokeOpacity?: number }
  | { kind: 'path'; d: string; fill?: string; stroke?: string; strokeWidth?: number; opacity?: number; strokeOpacity?: number }
  | { kind: 'polygon'; points: string; fill: string; opacity?: number }
  | { kind: 'line'; x1: number; y1: number; x2: number; y2: number; stroke: string; strokeWidth: number; strokeOpacity?: number }

export interface FolioArtwork {
  width: number
  height: number
  background: string
  palette: FolioPalette
  rotation: number
  cx: number
  cy: number
  shapes: FolioShape[]
  serial: string
}

interface PaletteAnchor {
  h0: number
  h1: number
  h2: number
  h3: number
}

// Curated perceptual harmony families inspired by archival book covers & Bauhaus prints.
// Combined with continuous ±17° hue drift + parameterized geometry for millions of unique, balanced cards.
const PALETTE_ANCHORS: readonly PaletteAnchor[] = [
  { h0: 232, h1: 268, h2: 332, h3: 32 },  // Observatory Indigo + Rose + Gold
  { h0: 14,  h1: 352, h2: 38,  h3: 52 },  // Terracotta + Vermilion + Champagne
  { h0: 174, h1: 204, h2: 152, h3: 46 },  // Deep Teal + Cerulean + Warm Sand
  { h0: 278, h1: 224, h2: 318, h3: 185 }, // Twilight Plum + Cobalt + Opal
  { h0: 342, h1: 18,  h2: 288, h3: 44 },  // Crimson Wax + Amber + Dusk Violet
  { h0: 208, h1: 182, h2: 256, h3: 24 },  // Aegean Blue + Seafoam + Sunset
  { h0: 148, h1: 176, h2: 88,  h3: 48 },  // Botanical Emerald + Sage + Gilded
  { h0: 25,  h1: 215, h2: 355, h3: 42 },  // Espresso Parchment + Slate Blue + Coral
]

function hashSeed(input: string): number {
  let h = 2166136261 >>> 0
  for (let i = 0; i < input.length; i++) {
    h ^= input.charCodeAt(i)
    h = Math.imul(h, 16777619)
  }
  return h >>> 0
}

function mulberry32(seedInt: number): () => number {
  let a = seedInt >>> 0
  return () => {
    a = (a + 0x6d2b79f5) >>> 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
}

/** Generate a truly random CSPRNG avatar seed (`ax-<16 hex chars>`). */
export function generateAvatarSeed(): string {
  const bytes = new Uint8Array(8)
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes)
  } else {
    for (let i = 0; i < bytes.length; i++) {
      bytes[i] = Math.floor(Math.random() * 256)
    }
  }
  return `ax-${Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('')}`
}

/** Extract the effective seed for a profile's avatar, falling back cleanly for legacy/peer profiles. */
export function resolveAvatarSeed(avatar: Avatar | null | undefined, fallback: string): string {
  if (avatar?.kind === 'folio' && avatar.value.seed.trim()) {
    return avatar.value.seed.trim()
  }
  const clean = fallback.trim()
  return clean || 'alexandria-default'
}

/** Short 4-hex collectible card serial derived from the seed. */
export function folioSerial(seed: string): string {
  const clean = seed.replace(/^ax-/i, '').replace(/[^a-f0-9]/gi, '')
  if (clean.length >= 4) {
    return clean.slice(-4).toUpperCase()
  }
  return hashSeed(seed).toString(16).padStart(8, '0').slice(-4).toUpperCase()
}

function makePalette(rng: () => number): FolioPalette {
  const anchor = PALETTE_ANCHORS[Math.floor(rng() * PALETTE_ANCHORS.length)] ?? PALETTE_ANCHORS[0]!
  const drift = Math.floor((rng() - 0.5) * 34)
  const wrap = (h: number) => (((h + drift) % 360) + 360) % 360
  const h0 = wrap(anchor.h0)
  const h1 = wrap(anchor.h1)
  const h2 = wrap(anchor.h2)
  const h3 = wrap(anchor.h3)
  const sat = 58 + Math.floor(rng() * 18)
  const darkBase = `hsl(${h0}, ${Math.min(72, sat)}%, ${19 + Math.floor(rng() * 9)}%)`
  const mid1 = `hsl(${h1}, ${Math.min(78, sat + 8)}%, ${46 + Math.floor(rng() * 10)}%)`
  const mid2 = `hsl(${h2}, ${Math.min(76, sat + 6)}%, ${54 + Math.floor(rng() * 10)}%)`
  const glow = `hsl(${h3}, ${Math.min(86, sat + 14)}%, ${76 + Math.floor(rng() * 10)}%)`
  return { darkBase, mid1, mid2, glow, accent: mid1 }
}

/** Derive the harmonious Prismatic Folio palette for a seed. */
export function folioPalette(seed: string): FolioPalette {
  const rng = mulberry32(hashSeed(seed))
  return makePalette(rng)
}

function f1(n: number): string {
  return n.toFixed(1)
}

/** Build deterministic Option B (Prismatic Folio) Bauhaus / book-cover SVG geometry for a seed. */
export function buildFolioArtwork(seed: string, aspect: FolioAspect = 'square'): FolioArtwork {
  const rng = mulberry32(hashSeed(seed))
  const palette = makePalette(rng)
  const { darkBase: c1, mid1: c2, mid2: c3, glow: c4 } = palette

  const width = aspect === 'banner' ? 320 : 100
  const height = aspect === 'banner' ? 96 : aspect === 'card' ? 118 : 100
  const layout = Math.floor(rng() * 6)
  const quarterRot = [0, 90, 180, 270][Math.floor(rng() * 4)] ?? 0
  const shapes: FolioShape[] = []
  let background = c1
  let rotation = 0
  const cx = width / 2
  const cy = aspect === 'card' ? 50 : height / 2

  if (aspect === 'banner') {
    // Wide editorial banner version sharing the exact same palette & layout motif
    const shift = 40 + rng() * 140
    if (layout === 0) {
      shapes.push(
        { kind: 'path', d: `M ${f1(shift)} 96 L ${f1(shift)} 48 A 48 48 0 0 1 ${f1(shift + 96)} 48 L ${f1(shift + 96)} 96 Z`, fill: c2 },
        { kind: 'circle', cx: shift + 48, cy: 26, r: 17, fill: c4 },
        { kind: 'path', d: `M ${f1(shift + 22)} 96 L ${f1(shift + 22)} 66 A 26 26 0 0 1 ${f1(shift + 74)} 66 L ${f1(shift + 74)} 96 Z`, fill: c3, opacity: 0.88 },
        { kind: 'circle', cx: shift + 150, cy: 52, r: 28, fill: c3, opacity: 0.25 },
        { kind: 'line', x1: 0, y1: 48, x2: 320, y2: 48, stroke: '#ffffff', strokeWidth: 0.9, strokeOpacity: 0.26 },
      )
    } else if (layout === 1) {
      background = c2
      const s1 = 90 + rng() * 90
      shapes.push(
        { kind: 'polygon', points: `0,0 ${f1(s1)},0 ${f1(s1 + 95)},96 0,96`, fill: c1 },
        { kind: 'polygon', points: `${f1(s1)},0 320,0 320,60 ${f1(s1 + 58)},60`, fill: c3, opacity: 0.82 },
        { kind: 'circle', cx: s1 + 78, cy: 36, r: 24, fill: c4, opacity: 0.92 },
        { kind: 'circle', cx: 64, cy: 62, r: 16, stroke: '#ffffff', strokeWidth: 2, strokeOpacity: 0.65 },
      )
    } else if (layout === 2) {
      shapes.push(
        { kind: 'path', d: 'M 0 0 L 96 0 A 96 96 0 0 1 0 96 Z', fill: c2 },
        { kind: 'path', d: 'M 320 0 L 320 96 A 96 96 0 0 1 224 0 Z', fill: c4, opacity: 0.9 },
        { kind: 'rect', x: 140, y: 42, width: 120, height: 54, fill: c3, opacity: 0.86 },
        { kind: 'circle', cx: 160, cy: 48, r: 24, fill: c1 },
        { kind: 'circle', cx: 160, cy: 48, r: 12, fill: c4 },
      )
    } else if (layout === 3) {
      const m1 = 105 + rng() * 70
      shapes.push(
        { kind: 'circle', cx: m1, cy: 32, r: 23, fill: c4 },
        { kind: 'circle', cx: m1 + 36, cy: 32, r: 16, fill: c3, opacity: 0.9 },
        { kind: 'path', d: 'M 0 64 Q 80 42 160 64 T 320 64 L 320 96 L 0 96 Z', fill: c2 },
        { kind: 'path', d: 'M 0 78 Q 90 62 180 78 T 320 78 L 320 96 L 0 96 Z', fill: c1, opacity: 0.52 },
      )
    } else if (layout === 4) {
      const cols = 6
      for (let i = 0; i < cols; i++) {
        shapes.push({
          kind: 'rect',
          x: 20 + i * 50,
          y: 0,
          width: 24,
          height: 96,
          fill: i % 2 === 0 ? c2 : c3,
          opacity: 0.42 + (i % 3) * 0.16,
        })
      }
      shapes.push(
        { kind: 'circle', cx: 215, cy: 48, r: 30, fill: c4 },
        { kind: 'circle', cx: 229, cy: 44, r: 24, fill: c1 },
      )
    } else {
      const fx = 110 + rng() * 100
      shapes.push(
        { kind: 'path', d: `M ${f1(fx)} 48 L ${f1(fx + 66)} 0 L 320 0 L 320 96 L ${f1(fx + 44)} 96 Z`, fill: c2, opacity: 0.9 },
        { kind: 'circle', cx: fx, cy: 48, r: 28, fill: c3, opacity: 0.85 },
        { kind: 'circle', cx: fx, cy: 48, r: 12, fill: c4 },
        { kind: 'circle', cx: fx + 62, cy: 34, r: 9, fill: c4, opacity: 0.92 },
        { kind: 'line', x1: fx - 54, y1: 48, x2: fx + 92, y2: 48, stroke: '#ffffff', strokeWidth: 1.1, strokeOpacity: 0.4 },
      )
    }
  } else if (layout === 0) {
    // Arch & Rising Sun
    const sunY = 24 + rng() * 16
    const archW = 30 + rng() * 8
    const left = 50 - archW
    const right = 50 + archW
    shapes.push(
      { kind: 'path', d: `M ${f1(left)} ${height} L ${f1(left)} 52 A ${f1(archW)} ${f1(archW)} 0 0 1 ${f1(right)} 52 L ${f1(right)} ${height} Z`, fill: c2 },
      { kind: 'circle', cx: 50, cy: sunY, r: 14 + rng() * 4, fill: c4 },
      { kind: 'path', d: `M 32 ${height} L 32 68 A 18 18 0 0 1 68 68 L 68 ${height} Z`, fill: c3, opacity: 0.88 },
      { kind: 'line', x1: left, y1: 52, x2: right, y2: 52, stroke: '#ffffff', strokeWidth: 0.9, strokeOpacity: 0.35 },
    )
  } else if (layout === 1) {
    // Diagonal Prism Fold
    background = c2
    const split = 32 + rng() * 34
    shapes.push(
      { kind: 'polygon', points: `0,0 ${f1(split)},0 100,${height} 0,${height}`, fill: c1 },
      { kind: 'circle', cx: 60 + rng() * 16, cy: 30 + rng() * 16, r: 20 + rng() * 4, fill: c4, opacity: 0.92 },
      { kind: 'polygon', points: `${f1(split)},0 100,0 100,${f1(height * 0.58)}`, fill: c3, opacity: 0.82 },
      { kind: 'circle', cx: 34, cy: 68, r: 13 + rng() * 3, stroke: '#ffffff', strokeWidth: 2, strokeOpacity: 0.7 },
    )
  } else if (layout === 2) {
    // Quarter-circle Mosaic (rotated cleanly around 50,50)
    rotation = quarterRot
    shapes.push(
      { kind: 'path', d: 'M 0 0 L 50 0 A 50 50 0 0 1 0 50 Z', fill: c2 },
      { kind: 'path', d: 'M 100 0 L 100 50 A 50 50 0 0 1 50 0 Z', fill: c4 },
      { kind: 'path', d: `M 50 50 L 100 50 L 100 ${height} L 50 ${height} Z`, fill: c3 },
      { kind: 'circle', cx: 50, cy: 50, r: 18, fill: c1 },
      { kind: 'circle', cx: 50, cy: 50, r: 9, fill: c4 },
    )
  } else if (layout === 3) {
    // Stepped Horizon & Twin Moons
    const m1x = 32 + rng() * 10
    const m2x = m1x + 26 + rng() * 8
    const my = 32 + rng() * 8
    shapes.push(
      { kind: 'circle', cx: m1x, cy: my, r: 20 + rng() * 3, fill: c4 },
      { kind: 'circle', cx: m2x, cy: my + 2, r: 14 + rng() * 3, fill: c3, opacity: 0.9 },
      { kind: 'path', d: `M 0 64 Q 25 50 50 64 T 100 64 L 100 ${height} L 0 ${height} Z`, fill: c2 },
      { kind: 'path', d: `M 0 78 Q 30 66 60 78 T 100 78 L 100 ${height} L 0 ${height} Z`, fill: c1, opacity: 0.55 },
    )
  } else if (layout === 4) {
    // Library Columns & Eclipse
    const colCount = 3 + Math.floor(rng() * 2)
    const gap = 100 / colCount
    for (let i = 0; i < colCount; i++) {
      shapes.push({
        kind: 'rect',
        x: i * gap + 4,
        y: 0,
        width: gap - 8,
        height,
        fill: i % 2 === 0 ? c2 : c3,
        opacity: 0.55 + (i % 2) * 0.25,
      })
    }
    const ex = 44 + rng() * 14
    const ey = 44 + rng() * 10
    shapes.push(
      { kind: 'circle', cx: ex, cy: ey, r: 24, fill: c4 },
      { kind: 'circle', cx: ex + 10, cy: ey - 4, r: 18, fill: c1 },
    )
  } else {
    // Compass Quadrant & Orbiting Moon
    rotation = quarterRot
    const satAngle = rng() * Math.PI * 2
    const sx = 50 + Math.cos(satAngle) * 30
    const sy = 50 + Math.sin(satAngle) * 30
    shapes.push(
      { kind: 'path', d: 'M 50 50 L 50 0 A 50 50 0 0 1 100 50 Z', fill: c2 },
      { kind: 'path', d: `M 50 50 L 0 50 L 0 ${height} L 50 ${height} Z`, fill: c3, opacity: 0.82 },
      { kind: 'circle', cx: 50, cy: 50, r: 22, fill: c1 },
      { kind: 'circle', cx: 50, cy: 50, r: 11, fill: c4 },
      { kind: 'circle', cx: 50, cy: 50, r: 30, stroke: '#ffffff', strokeWidth: 1.2, strokeOpacity: 0.5 },
      { kind: 'circle', cx: sx, cy: sy, r: 5.5, fill: c4 },
    )
  }

  return {
    width,
    height,
    background,
    palette,
    rotation,
    cx,
    cy,
    shapes,
    serial: folioSerial(seed),
  }
}
