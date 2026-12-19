/**
 * Course and tutorial covers in the design language of the bundled example
 * courses (`demo-world/content/*.json`, `thumbnail_svg`).
 *
 * Every cover is a 640×360 SVG: a solid background in one palette colour,
 * three faint cream halos, fourteen cream stars down the edges, one bold
 * centred motif, and a navy wave along the bottom. The generator is pure and
 * deterministic: the same options give the same string. Given the seed (the
 * example's position in the bundled corpus), palette and motif, it emits each
 * bundled cover byte for byte (see `courseCover.test.ts`).
 *
 * Output holds only `rect`, `circle` and `path` inside the root `svg`: no
 * script, text, link, style or external reference.
 */

const CREAM = '#fffaec'
const GOLD = '#ffda91'
const NAVY = '#121933'

/** Background and accent pairs used by the bundled covers. */
export const COVER_PALETTES = {
  indigo: { background: '#393e83', accent: '#999dfb' },
  teal: { background: '#195656', accent: '#55c6b5' },
  plum: { background: '#713a59', accent: '#e892a1' },
  blue: { background: '#284b76', accent: '#72b8f9' },
  ember: { background: '#6d432f', accent: '#f59f72' },
  violet: { background: '#513a76', accent: '#b598ea' },
} as const

export type CoverPaletteId = keyof typeof COVER_PALETTES
export const COVER_PALETTE_IDS = Object.keys(COVER_PALETTES) as CoverPaletteId[]

/** Every motif the bundled covers use, in a stable order. */
export const COVER_MOTIFS = [
  'tree',
  'network',
  'browser-code',
  'browser-layout',
  'tiles-lock',
  'tiles-path',
  'venn',
  'venn-people',
  'venn-plus',
  'institution',
  'institution-highlight',
  'speech-letters',
  'speech-question',
  'growth-chart',
  'regression',
  'exchange',
  'bars',
] as const

export type CoverMotif = typeof COVER_MOTIFS[number]

export interface CourseCoverOptions {
  /** Places the stars and shades the tile motifs. Any integer. */
  seed: number
  palette: CoverPaletteId
  motif: CoverMotif
  /**
   * Marks the cover as a video: a play button over the motif, or in place of
   * a browser motif's screen contents.
   */
  play?: boolean
}

/**
 * Cover palette for an atlas field slot (`--atlas-field-<slot % 9>` in
 * `main.css`), by nearest hue among the bundled palettes.
 */
const FIELD_PALETTES: readonly CoverPaletteId[] = [
  'indigo', // 0 indigo
  'ember', // 1 orange
  'teal', // 2 teal
  'violet', // 3 purple
  'plum', // 4 rose
  'blue', // 5 blue
  'ember', // 6 olive
  'ember', // 7 brown
  'teal', // 8 green
]

export function paletteForFieldSlot(slot: number): CoverPaletteId {
  return FIELD_PALETTES[mod(Math.trunc(slot), FIELD_PALETTES.length)] ?? 'indigo'
}

export function isCoverMotif(value: unknown): value is CoverMotif {
  return COVER_MOTIFS.some(motif => motif === value)
}

export function isCoverPalette(value: unknown): value is CoverPaletteId {
  return COVER_PALETTE_IDS.some(id => id === value)
}

/** The star layout repeats after this many seeds; tiles repeat within it. */
const SEED_PERIOD = 80080

function mod(value: number, size: number): number {
  return ((value % size) + size) % size
}

/** FNV-1a, 32-bit: a stable hash for picking a starting cover from a key. */
function hash(text: string): number {
  let h = 0x811c9dc5
  for (let i = 0; i < text.length; i++) {
    h ^= text.charCodeAt(i)
    h = Math.imul(h, 0x01000193)
  }
  return h >>> 0
}

/** The starting cover for a key (a course id or title); the palette follows the field when one is known. */
export function defaultCoverOptions(key: string, fieldSlot: number | null = null): CourseCoverOptions {
  const h = hash(key)
  return {
    seed: h % SEED_PERIOD,
    motif: COVER_MOTIFS[(h >>> 8) % COVER_MOTIFS.length] ?? 'tree',
    palette: fieldSlot === null ? COVER_PALETTE_IDS[(h >>> 16) % COVER_PALETTE_IDS.length] ?? 'indigo' : paletteForFieldSlot(fieldSlot),
    play: false,
  }
}

/** The next cover in a deterministic shuffle: another motif and star layout, same palette and play badge. */
export function shuffleCover(options: CourseCoverOptions): CourseCoverOptions {
  const h = hash(`${options.seed}:${options.motif}`)
  const current = COVER_MOTIFS.indexOf(options.motif)
  const step = 1 + ((h >>> 8) % (COVER_MOTIFS.length - 1))
  return {
    ...options,
    seed: h % SEED_PERIOD,
    motif: COVER_MOTIFS[mod(current + step, COVER_MOTIFS.length)] ?? 'tree',
  }
}

// ── Shapes ──────────────────────────────────────────────────────────

function rect(x: number, y: number, width: number, height: number, rx: number, fill: string, opacity = 1): string {
  return `<rect x="${x}" y="${y}" width="${width}" height="${height}" rx="${rx}" fill="${fill}" opacity="${opacity}"/>`
}

function circle(cx: number, cy: number, r: number, fill: string, opacity = 1): string {
  return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="${fill}" opacity="${opacity}"/>`
}

function ring(cx: number, cy: number, r: number, stroke: string): string {
  return `<circle cx="${cx}" cy="${cy}" r="${r}" fill="none" stroke="${stroke}" stroke-width="5"/>`
}

function stroke(d: string, color: string, width: number): string {
  return path(d, 'none', color, width)
}

function shape(d: string, fill: string): string {
  return path(d, fill, 'none', 4)
}

function path(d: string, fill: string, strokeColor: string, width: number, opacity = 1): string {
  return `<path d="${d}" fill="${fill}" stroke="${strokeColor}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round" opacity="${opacity}"/>`
}

// ── Motifs ──────────────────────────────────────────────────────────

interface Colors { background: string, accent: string }
type Point = readonly [number, number]

function node([x, y]: Point, fill: string): string {
  return circle(x, y, 25, NAVY) + circle(x, y, 18, fill)
}

function edge([x1, y1]: Point, [x2, y2]: Point, color: string): string {
  return stroke(`M${x1} ${y1}L${x2} ${y2}`, color, 4)
}

function tree({ accent }: Colors): string {
  const root: Point = [320, 66], left: Point = [220, 175], right: Point = [420, 175]
  const leaves: Point[] = [[151, 278], [276, 278], [364, 278], [489, 278]]
  const edges: [Point, Point][] = [[root, left], [root, right], [left, leaves[0]!], [left, leaves[1]!], [right, leaves[2]!], [right, leaves[3]!]]
  const nodes: [Point, string][] = [[root, GOLD], [left, CREAM], [right, CREAM], [leaves[0]!, GOLD], [leaves[1]!, CREAM], [leaves[2]!, CREAM], [leaves[3]!, GOLD]]
  return edges.map(([a, b]) => edge(a, b, accent)).join('') + nodes.map(([p, fill]) => node(p, fill)).join('')
}

function network({ accent }: Colors): string {
  const layers: [Point, string][][] = [
    [[[172, 103], GOLD], [[172, 180], CREAM], [[172, 257], CREAM]],
    [[[320, 65], GOLD], [[320, 143], CREAM], [[320, 221], CREAM], [[320, 299], GOLD]],
    [[[468, 143], CREAM], [[468, 221], CREAM]],
  ]
  let edges = ''
  for (let i = 0; i + 1 < layers.length; i++) {
    for (const [from] of layers[i]!) for (const [to] of layers[i + 1]!) edges += edge(from, to, accent)
  }
  return edges + layers.flat().map(([p, fill]) => node(p, fill)).join('')
}

const PLAY_TRIANGLE = 'M299 140L365 180L299 220Z'

function browser({ background, accent }: Colors, content: string): string {
  return rect(161, 71, 338, 236, 17, NAVY) + rect(151, 58, 338, 236, 17, CREAM)
    + circle(173, 78, 5, background) + circle(190, 78, 5, accent) + circle(207, 78, 5, accent)
    + rect(166, 98, 308, 181, 8, background) + content
}

function code(): string {
  return stroke('M265 155l-40 34 40 34M375 155l40 34-40 34', CREAM, 11) + stroke('M338 138l-36 102', GOLD, 11)
}

function layout({ accent }: Colors): string {
  return rect(178, 110, 86, 157, 6, accent) + rect(276, 110, 186, 65, 6, GOLD)
    + rect(276, 186, 90, 81, 6, CREAM) + rect(372, 186, 90, 81, 6, CREAM)
    + path('M354 156l12 92 20-24 24 30 14-13-26-30 31-10Z', NAVY, CREAM, 4)
}

function tiles({ accent }: Colors, seed: number): string {
  let out = ''
  for (let row = 0; row < 5; row++) {
    for (let col = 0; col < 5; col++) {
      const fill = mod(2 * col + seed, 5) < 2 ? accent : CREAM
      out += rect(196 + 51 * col, 55 + 51 * row, 44, 44, 9, fill, 0.26 + mod(3 * seed + row + 3 * col, 7) * 0.1)
    }
  }
  return out
}

function lock(): string {
  return stroke('M276 168v-27a44 44 0 0 1 88 0v27', CREAM, 16) + rect(251, 155, 138, 106, 17, NAVY)
    + circle(320, 199, 13, GOLD) + stroke('M320 200v25', GOLD, 10)
}

function venn({ accent }: Colors, inner: (x: number, y: number) => string = () => ''): string {
  const circles: [number, number, string, string][] = [[260, 146, accent, CREAM], [380, 146, GOLD, GOLD], [320, 232, CREAM, accent]]
  return circles.map(([x, y, fill, edgeColor]) => circle(x, y, 83, fill, 0.38) + ring(x, y, 83, edgeColor) + inner(x, y)).join('')
}

function person(x: number, y: number): string {
  return circle(x, y - 21, 18, NAVY) + rect(x - 32, y + 3, 64, 30, 15, NAVY)
}

function institution({ accent }: Colors, highlight: boolean): string {
  let columns = ''
  for (let i = 0; i < 5; i++) columns += rect(185 + 60 * i, 185, 30, 91, 4, highlight && i === 2 ? GOLD : CREAM)
  return circle(392, 111, 67, GOLD) + shape('M140 154L320 63 500 154Z', CREAM) + rect(155, 164, 330, 13, 5, NAVY)
    + columns + rect(154, 283, 332, 13, 4, accent) + rect(130, 302, 380, 11, 4, CREAM)
}

function speech(glyph: string): string {
  return shape('M147 68h240v135H226l-58 43v-43h-21Z', CREAM) + shape('M286 150h207v115h-25v39l-54-39H286Z', NAVY)
    + circle(348, 207, 10, GOLD) + circle(388, 207, 10, GOLD) + circle(428, 207, 10, GOLD) + glyph
}

function chart({ accent }: Colors, plot: string): string {
  return stroke('M156 61v228h340', accent, 5) + stroke('M168 265L478 84', GOLD, 7) + plot
}

const SCATTER_Y = [220, 248, 213, 241, 206, 171, 199, 164, 129, 157, 122, 87, 115]

function exchange(): string {
  return stroke('M213 120h214l-38-38M427 240H213l38 38', GOLD, 14) + circle(210, 120, 24, CREAM) + circle(430, 240, 24, CREAM)
}

function bars({ accent }: Colors): string {
  const heights = [84, 229, 171, 113, 55, 200]
  const fills = [accent, CREAM, accent, GOLD, accent, CREAM]
  return heights.map((h, i) => rect(145 + 60 * i, 293 - h, 48, h, 22, fills[i]!)).join('')
}

function motif(name: CoverMotif, colors: Colors, seed: number, play: boolean): string {
  switch (name) {
    case 'tree': return tree(colors)
    case 'network': return network(colors)
    case 'browser-code': return browser(colors, play ? shape(PLAY_TRIANGLE, GOLD) : code())
    case 'browser-layout': return browser(colors, play ? shape(PLAY_TRIANGLE, GOLD) : layout(colors))
    case 'tiles-lock': return tiles(colors, seed) + lock()
    case 'tiles-path': return tiles(colors, seed) + stroke('M217 77l102 102 103-51-51 153', GOLD, 9)
    case 'venn': return venn(colors)
    case 'venn-people': return venn(colors, person)
    case 'venn-plus': return venn(colors) + shape('M294 158v28h-26v24h26v28h52v-28h26v-24h-26v-28Z', NAVY)
    case 'institution': return institution(colors, false)
    case 'institution-highlight': return institution(colors, true)
    case 'speech-letters': return speech(stroke('M194 161l26-63 26 63m-41-21h30', colors.background, 9) + stroke('M310 177h51m-12 0v62m-21-62v37q-27 2-13-19', GOLD, 6))
    case 'speech-question': return speech(stroke('M239 113q1-19 24-19c30 0 30 28 12 33l-12 8v5m0 15v1', colors.background, 9))
    case 'growth-chart': return chart(colors, stroke('M168 265Q420 265 464 52', CREAM, 7))
    case 'regression': return chart(colors, SCATTER_Y.map((y, i) => circle(184 + 23 * i, y, 8, CREAM)).join(''))
    case 'exchange': return exchange()
    case 'bars': return bars(colors)
  }
}

function usesScreen(name: CoverMotif): boolean {
  return name === 'browser-code' || name === 'browser-layout'
}

// ── Cover ───────────────────────────────────────────────────────────

function stars(seed: number): string {
  let out = ''
  for (let j = 0; j < 14; j++) {
    const x = j % 2 === 0 ? 26 + mod(29 * seed - 9 * j, 80) : 535 + mod(29 * seed - 9 * j + 39, 80)
    out += circle(x, 38 + mod(17 * seed + 83 * j, 286), j % 3 === 0 ? 4 : 2, CREAM, 0.58)
  }
  return out
}

export function generateCourseCover(options: CourseCoverOptions): string {
  const seed = Number.isFinite(options.seed) ? mod(Math.trunc(options.seed), SEED_PERIOD) : 0
  const colors = COVER_PALETTES[options.palette]
  const play = options.play === true
  return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360" width="100%" height="100%" aria-hidden="true">'
    + rect(0, 0, 640, 360, 0, colors.background)
    + circle(320, 178, 278, CREAM, 0.045) + circle(320, 178, 216, CREAM, 0.045) + circle(320, 178, 153, CREAM, 0.045)
    + stars(seed)
    + motif(options.motif, colors, seed, play)
    + (play && !usesScreen(options.motif) ? circle(320, 180, 65, NAVY) + shape(PLAY_TRIANGLE, GOLD) : '')
    + path('M0 330Q156 284 331 338T640 301V360H0Z', NAVY, 'none', 0, 0.38)
    + '</svg>'
}

/**
 * The cover a course with no saved one shows: its starting cover, drawn from
 * its id, so the same course always gets the same picture.
 */
export function fallbackCourseCover(course: { id: string }): string {
  return generateCourseCover(defaultCoverOptions(course.id))
}
