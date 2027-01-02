// Which numbers in a scene the lesson bears out. A model that plans a scene
// must take its numbers from the lesson, or show the sum that makes them.
import { MAX_DOUBTS, type Picture, type Scene } from './model'

/** A number the model worked out, and the sum it gave for it. */
export interface Working { result: number, from: string }

/** The zero of each set of digits the app's languages are written with. */
const ZEROS = [0x30, 0x660, 0x6F0, 0x966, 0x9E6, 0xC66]
const plainDigits = (text: string) => text.replace(/\p{Nd}/gu, (digit) => {
  const code = digit.codePointAt(0)!
  const zero = ZEROS.find(start => code >= start && code < start + 10)
  return zero === undefined ? digit : String(code - zero)
})

/** Digits with separators inside: 1,200 or 3,89,050 or 1.200,50 or 1 200. */
const NUMBER = /\d+(?:[.,’٫٬\u00A0\u202F]\d+)*/gu
const tokens = (text: string) => plainDigits(text).match(NUMBER) ?? []

/** What a written number may mean. "1,200" is 1200, or 1.2 to some readers. */
function readings(token: string): number[] {
  const marks = [...token.matchAll(/\D/gu)].map(mark => mark[0])
  const last = marks[marks.length - 1]
  if (last === undefined) return [Number(token)]
  const parts = token.split(/\D/u)
  const found: number[] = []
  // Groups of three, or of two before the last three.
  const grouped = (groups: string[]) => groups.slice(1).every((group, i) => group.length === 3 || (group.length === 2 && i < groups.length - 2)) && (groups.length === 1 || groups[groups.length - 1]!.length === 3)
  if (new Set(marks).size === 1 && grouped(parts)) found.push(Number(parts.join('')))
  const whole = parts.slice(0, -1)
  if (marks.slice(0, -1).every(mark => mark !== last) && grouped(whole)) found.push(Number(`${whole.join('')}.${parts[parts.length - 1]}`))
  // A list such as "3,4,5", or a date.
  return found.length ? found : parts.map(Number)
}

/** Works out a sum of plain numbers. Null when it is not one. */
export function workOut(sum: string): { value: number, used: number[] } | null {
  const text = plainDigits(sum.split('=')[0]!).replace(/[×✕]/gu, '*').replace(/÷/gu, '/').replace(/[−–]/gu, '-')
    .replace(/(\d)[,\u00A0\u202F](?=\d{2,3}(?:\D|$))/gu, '$1').replace(/[$€£₹¥]/gu, '')
  const parts = text.match(/\d+(?:\.\d+)?|[-+*/()%]/gu) ?? []
  if (!parts.length || parts.join('') !== text.replace(/\s/gu, '')) return null
  const used: number[] = []
  let at = 0
  const fail = () => { throw new Error('not a sum') }
  function unit(): number {
    const part = parts[at++]
    let value: number
    if (part === '(') { value = add(); if (parts[at++] !== ')') fail() }
    else if (part === '-') return -unit()
    else if (part && /\d/u.test(part)) { value = Number(part); used.push(value) }
    else return fail()
    while (parts[at] === '%') { at++; value /= 100 }
    return value
  }
  function times(): number {
    let value = unit()
    while (parts[at] === '*' || parts[at] === '/') value = parts[at++] === '*' ? value * unit() : value / unit()
    return value
  }
  function add(): number {
    let value = times()
    while (parts[at] === '+' || parts[at] === '-') value = parts[at++] === '+' ? value + times() : value - times()
    return value
  }
  try {
    const value = add()
    return at === parts.length && Number.isFinite(value) ? { value, used } : null
  }
  catch { return null }
}

/** Whether `written` is `exact`, or `exact` rounded to as many places. */
function rounds(exact: number, written: number): boolean {
  const places = (String(written).split('.')[1] ?? '').length
  return Math.abs(exact - written) <= 0.5 * 10 ** -places + 1e-9
}

/** Every number a picture shows, as it is written there. */
function shown(picture: Picture): string[] {
  const found: string[] = []
  const collect = (value: unknown, name = '') => {
    // When an item appears is not on the picture.
    if (name === 'at') return
    if (typeof value === 'number') found.push(String(value))
    else if (typeof value === 'string') found.push(...tokens(value))
    else if (typeof value === 'object' && value !== null) for (const [key, inner] of Object.entries(value)) collect(inner, key)
  }
  collect(picture)
  return found
}
const inScene = (scene: Pick<Scene, 'narration' | 'picture'>) => [...new Set([...shown(scene.picture), ...tokens(scene.narration)])]

/** The numbers in a drafted scene that are neither in the lesson nor follow from it. */
export function doubtful(scene: Pick<Scene, 'narration' | 'picture'>, lesson: string, workings: readonly Working[]): string[] {
  const known = new Set([0, 1, ...tokens(lesson).flatMap(readings)])
  for (const { result, from } of workings) {
    const sum = workOut(from)
    // 100 makes a percentage of anything.
    if (sum && sum.used.every(number => number === 100 || known.has(number)) && rounds(sum.value, result)) known.add(result)
  }
  return inScene(scene).filter(token => !readings(token).some(number => known.has(number))).slice(0, MAX_DOUBTS)
}

/** Those doubts whose number is still in the scene. */
export function openDoubts(scene: Scene): string[] {
  if (!scene.doubts) return []
  const there = new Set(inScene(scene))
  return scene.doubts.filter(number => there.has(number))
}
