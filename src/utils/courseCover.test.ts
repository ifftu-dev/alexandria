import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, test } from 'vitest'
import { sanitizeSvg } from '@/utils/sanitize'
import {
  COVER_MOTIFS,
  COVER_PALETTE_IDS,
  COVER_PALETTES,
  defaultCoverOptions,
  generateCourseCover,
  paletteForFieldSlot,
  shuffleCover,
  type CourseCoverOptions,
} from './courseCover'

const corpus = (name: string) =>
  JSON.parse(readFileSync(join(process.cwd(), 'demo-world/content', name), 'utf8')) as { courses: { id: string, thumbnail_svg: string }[] }

/** Each bundled cover's position in the corpus (courses, then resources) is its seed. */
const SEEDED: [string, Omit<CourseCoverOptions, 'seed'>][] = [
  ['course_algo_101', { palette: 'indigo', motif: 'tree' }],
  ['course_web_fullstack', { palette: 'teal', motif: 'browser-code' }],
  ['course_ml_foundations', { palette: 'plum', motif: 'network' }],
  ['course_crypto_101', { palette: 'blue', motif: 'tiles-lock' }],
  ['course_ux_design', { palette: 'ember', motif: 'browser-layout' }],
  ['course_math_discrete', { palette: 'violet', motif: 'venn' }],
  ['course_civics_101', { palette: 'teal', motif: 'institution' }],
  ['course_leadership_101', { palette: 'plum', motif: 'venn-people' }],
  ['course_english_hindi_101', { palette: 'blue', motif: 'speech-letters' }],
  ['course_tut_bigO', { palette: 'ember', motif: 'growth-chart' }],
  ['course_tut_asyncawait', { palette: 'violet', motif: 'exchange' }],
  ['course_tut_ml_regression', { palette: 'indigo', motif: 'regression' }],
  ['course_tut_aes', { palette: 'plum', motif: 'tiles-path' }],
  ['course_tut_ux_interviews', { palette: 'blue', motif: 'speech-question' }],
  ['course_tut_civ_constitution', { palette: 'ember', motif: 'institution-highlight' }],
  ['course_tut_civ_budget', { palette: 'violet', motif: 'bars' }],
  ['course_plugin_demo', { palette: 'indigo', motif: 'venn-plus' }],
  ['algorithm-video-lab', { palette: 'teal', motif: 'tree', play: true }],
  ['web-video-lab', { palette: 'blue', motif: 'browser-code', play: true }],
]

function shapeSignature(svg: string) {
  const root = new DOMParser().parseFromString(svg, 'image/svg+xml').documentElement
  return [root, ...root.querySelectorAll('*')].map(el =>
    `${el.localName}(${[...el.attributes].map(a => `${a.name}=${a.value}`).sort().join(',')})`)
}

describe('bundled covers', () => {
  const bundled = [...corpus('courses.json').courses, ...corpus('resources.json').courses]

  test('the table names every bundled cover in corpus order', () => {
    expect(bundled.map(course => course.id)).toEqual(SEEDED.map(([id]) => id))
  })

  test.each(SEEDED.map(([id, options], seed) => [id, seed, options] as const))('%s is reproduced byte for byte', (id, seed, options) => {
    const stored = bundled.find(course => course.id === id)?.thumbnail_svg
    expect(generateCourseCover({ seed, ...options })).toBe(stored)
  })

  test('every motif appears in the bundled corpus', () => {
    expect(new Set(SEEDED.map(([, options]) => options.motif))).toEqual(new Set(COVER_MOTIFS))
  })
})

describe('generateCourseCover', () => {
  const every = COVER_MOTIFS.flatMap(motif => COVER_PALETTE_IDS.flatMap(palette =>
    [false, true].map(play => ({ seed: 4242, motif, palette, play }))))

  test('the same options give the same cover, and the seed moves the stars', () => {
    const options: CourseCoverOptions = { seed: 7, palette: 'teal', motif: 'tree' }
    expect(generateCourseCover(options)).toBe(generateCourseCover({ ...options }))
    expect(generateCourseCover({ ...options, seed: 8 })).not.toBe(generateCourseCover(options))
    expect(generateCourseCover({ ...options, seed: 7 + 80080 })).toBe(generateCourseCover(options))
    expect(generateCourseCover({ ...options, seed: -3 })).toBe(generateCourseCover({ ...options, seed: 80077 }))
  })

  test.each(every)('$motif / $palette / play $play is a 640x360 SVG of shapes only in the palette', (options) => {
    const svg = generateCourseCover(options)
    const doc = new DOMParser().parseFromString(svg, 'image/svg+xml')
    expect(doc.getElementsByTagName('parsererror')).toHaveLength(0)
    const root = doc.documentElement
    expect(root.localName).toBe('svg')
    expect(root.getAttribute('viewBox')).toBe('0 0 640 360')
    const tags = new Set([...root.querySelectorAll('*')].map(el => el.localName))
    expect([...tags].every(tag => ['rect', 'circle', 'path'].includes(tag))).toBe(true)
    expect(svg).not.toMatch(/href|url\(|script|foreignObject|style|\son[a-z]+=/i)
    const { background, accent } = COVER_PALETTES[options.palette]
    const colors = new Set(svg.match(/#[0-9a-f]{6}/g))
    expect(colors.has(background)).toBe(true)
    for (const color of colors) expect(['#fffaec', '#ffda91', '#121933', background, accent]).toContain(color)
    // Fourteen stars and a wave frame every motif.
    expect(svg.match(/opacity="0\.58"/g)).toHaveLength(14)
    expect(svg.endsWith('<path d="M0 330Q156 284 331 338T640 301V360H0Z" fill="#121933" stroke="none" stroke-width="0" stroke-linecap="round" stroke-linejoin="round" opacity="0.38"/></svg>')).toBe(true)
  })

  test.each(COVER_MOTIFS)('%s survives the app sanitiser without loss', (motif) => {
    for (const play of [false, true]) {
      const svg = generateCourseCover({ seed: 11, palette: 'violet', motif, play })
      expect(shapeSignature(sanitizeSvg(svg))).toEqual(shapeSignature(svg))
    }
  })

  test('every motif draws something different', () => {
    const covers = COVER_MOTIFS.map(motif => generateCourseCover({ seed: 1, palette: 'blue', motif }))
    expect(new Set(covers).size).toBe(COVER_MOTIFS.length)
  })
})

describe('choosing a cover', () => {
  test('a field slot picks its palette, wrapping like the atlas colours', () => {
    expect(paletteForFieldSlot(0)).toBe('indigo')
    expect(paletteForFieldSlot(2)).toBe('teal')
    expect(paletteForFieldSlot(9)).toBe(paletteForFieldSlot(0))
    expect(defaultCoverOptions('course-x', 5).palette).toBe('blue')
  })

  test('the starting cover depends only on its key', () => {
    expect(defaultCoverOptions('course-x')).toEqual(defaultCoverOptions('course-x'))
    expect(defaultCoverOptions('course-x')).not.toEqual(defaultCoverOptions('course-y'))
  })

  test('shuffling is deterministic, keeps the palette, and always changes the motif', () => {
    let options = defaultCoverOptions('tutorial')
    const seen = new Set<string>()
    for (let i = 0; i < 40; i++) {
      const next = shuffleCover(options)
      expect(next).toEqual(shuffleCover(options))
      expect(next.motif).not.toBe(options.motif)
      expect(next.palette).toBe(options.palette)
      seen.add(next.motif)
      options = next
    }
    expect(seen.size).toBeGreaterThan(8)
  })
})
