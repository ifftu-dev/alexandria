import { COVER_PALETTE_IDS, type CoverPaletteId } from '@/utils/courseCover'

/**
 * A lesson video as its author edits it: words to say and a picture to draw
 * for each scene. Alexandria draws every picture from the fixed layouts
 * below, so a plan holds values only, never code, markup or addresses.
 *
 * `at` is the sentence of the narration (counting from 1) that brings an item
 * on screen, or a person to speak. Without it, or at 0, items spread evenly over the
 * narration.
 */
export interface VideoPlan {
  version: 1
  title: string
  language: string
  palette: CoverPaletteId
  /** The speaker for scenes without a recording. None means the author records. */
  voice: string | null
  sayings: Saying[]
  scenes: Scene[]
}

/** How a voice should say a name or a term. Captions keep the written form. */
export interface Saying { written: string, spoken: string }

/** The author's own voice for one scene. */
export interface Recording {
  cid: string
  /** The narration that was read. Other words need another reading. */
  said: string
  /** Where each sentence starts, then where the last one ends, in seconds. */
  cuts: number[]
}

export interface Scene {
  id: string
  title: string
  narration: string
  /** Kept as it is when the rest of the plan is drafted again. */
  locked: boolean
  picture: Picture
  recording?: Recording
  /** Numbers AI wrote that the lesson does not bear out, until the author says they are right. */
  doubts?: string[]
}

interface Timed {
  at?: number
}

export const PLACES = ['plain', 'shop', 'office'] as const
export const WEATHERS = ['clear', 'snow', 'rain'] as const
export const MOODS = ['calm', 'happy', 'worried', 'puzzled'] as const
export const LOOKS = ['a', 'b', 'c', 'd', 'e', 'f'] as const

export interface Person extends Timed {
  name: string
  look: (typeof LOOKS)[number]
  mood: (typeof MOODS)[number]
  says?: string
}

export interface StoryPicture {
  layout: 'story'
  place: (typeof PLACES)[number]
  weather: (typeof WEATHERS)[number]
  /** Words on the shop sign or the office screen. */
  sign: string
  people: Person[]
}
export interface TitlePicture { layout: 'title', heading: string, detail: string }
export interface StepsPicture { layout: 'steps', heading: string, items: (Timed & { label: string, detail: string })[] }
export interface ComparePicture { layout: 'compare', heading: string, sides: (Timed & { title: string, points: string[] })[] }
export interface BarsPicture {
  layout: 'bars'
  heading: string
  prefix: string
  suffix: string
  series: string[]
  groups: (Timed & { label: string, values: number[] })[]
}
export interface FormulaPicture { layout: 'formula', heading: string, lines: (Timed & { left: string, right: string })[] }
export interface SchedulePicture {
  layout: 'schedule'
  heading: string
  unit: string
  tasks: (Timed & { label: string, start: number, length: number, critical: boolean })[]
}
export interface DecisionPicture { layout: 'decision', question: string, branches: (Timed & { answer: string, outcome: string })[] }
export interface QuestionPicture { layout: 'question', prompt: string, options: string[] }

export type Picture =
  | TitlePicture | StoryPicture | StepsPicture | ComparePicture | BarsPicture
  | FormulaPicture | SchedulePicture | DecisionPicture | QuestionPicture
export type LayoutId = Picture['layout']
export const LAYOUT_IDS = ['title', 'story', 'steps', 'compare', 'bars', 'formula', 'schedule', 'decision', 'question'] as const satisfies readonly LayoutId[]

export const MAX_SCENES = 20
export const MAX_NARRATION = 1_200
export const MAX_SAYINGS = 40
export const MAX_DOUBTS = 40

/** Why a plan was refused, naming the field. */
export class PlanError extends Error {}

type Fields = Record<string, unknown>

function fields(value: unknown, where: string): Fields {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) throw new PlanError(`${where} must be an object`)
  return value as Fields
}
function text(from: Fields, key: string, max: number, where: string, required = true): string {
  const value = from[key]
  if ((value === undefined || value === null) && !required) return ''
  if (typeof value !== 'string') throw new PlanError(`${where}.${key} must be text`)
  const clean = value.trim()
  if (required && !clean) throw new PlanError(`${where}.${key} is empty`)
  if ([...clean].length > max) throw new PlanError(`${where}.${key} is longer than ${max} characters`)
  return clean
}
function number(from: Fields, key: string, where: string, min = -1e12, max = 1e12): number {
  const value = from[key]
  if (typeof value !== 'number' || !Number.isFinite(value) || value < min || value > max) throw new PlanError(`${where}.${key} must be a number from ${min} to ${max}`)
  return value
}
function list<T>(from: Fields, key: string, min: number, max: number, where: string, read: (value: unknown, where: string) => T): T[] {
  const value = from[key]
  if (!Array.isArray(value) || value.length < min || value.length > max) throw new PlanError(`${where}.${key} needs ${min} to ${max} entries`)
  return value.map((entry, i) => read(entry, `${where}.${key}[${i}]`))
}
function choice<T extends string>(from: Fields, key: string, allowed: readonly T[], where: string): T {
  const found = allowed.find(option => option === from[key])
  if (!found) throw new PlanError(`${where}.${key} must be one of ${allowed.join(', ')}`)
  return found
}
function timing(from: Fields, where: string): Timed {
  return from.at === undefined || from.at === null || from.at === 0 ? {} : { at: Math.round(number(from, 'at', where, 1, 60)) }
}
const words = (max: number) => (value: unknown, where: string) => text({ value }, 'value', max, where)

function readPicture(value: unknown, where: string): Picture {
  const from = fields(value, where)
  const layout = choice(from, 'layout', LAYOUT_IDS, where)
  const heading = (required = true) => text(from, 'heading', 90, where, required)
  switch (layout) {
    case 'title': return { layout, heading: heading(), detail: text(from, 'detail', 140, where, false) }
    case 'story': return {
      layout,
      place: choice(from, 'place', PLACES, where),
      weather: choice(from, 'weather', WEATHERS, where),
      sign: text(from, 'sign', 28, where, false),
      people: list(from, 'people', 1, 3, where, (entry, at) => {
        const person = fields(entry, at)
        const says = text(person, 'says', 90, at, false)
        return {
          name: text(person, 'name', 20, at),
          look: choice(person, 'look', LOOKS, at),
          mood: choice(person, 'mood', MOODS, at),
          ...(says ? { says } : {}),
          ...timing(person, at),
        }
      }),
    }
    case 'steps': return { layout, heading: heading(), items: list(from, 'items', 2, 5, where, (entry, at) => {
      const item = fields(entry, at)
      return { label: text(item, 'label', 40, at), detail: text(item, 'detail', 80, at, false), ...timing(item, at) }
    }) }
    case 'compare': return { layout, heading: heading(), sides: list(from, 'sides', 2, 2, where, (entry, at) => {
      const side = fields(entry, at)
      return { title: text(side, 'title', 40, at), points: list(side, 'points', 1, 4, at, words(70)), ...timing(side, at) }
    }) }
    case 'bars': {
      const series = list(from, 'series', 1, 3, where, words(24))
      // More bars than this leave no room for their values.
      if (Array.isArray(from.groups) && from.groups.length * series.length > 12) throw new PlanError(`${where} has more than 12 bars`)
      return {
        layout, heading: heading(), prefix: text(from, 'prefix', 4, where, false), suffix: text(from, 'suffix', 12, where, false), series,
        groups: list(from, 'groups', 1, 6, where, (entry, at) => {
          const group = fields(entry, at)
          return {
            label: text(group, 'label', 28, at),
            values: list(group, 'values', series.length, series.length, at, (v, place) => number({ v }, 'v', place, 0)),
            ...timing(group, at),
          }
        }),
      }
    }
    case 'formula': return { layout, heading: heading(), lines: list(from, 'lines', 1, 4, where, (entry, at) => {
      const line = fields(entry, at)
      return { left: text(line, 'left', 48, at), right: text(line, 'right', 24, at), ...timing(line, at) }
    }) }
    case 'schedule': return { layout, heading: heading(), unit: text(from, 'unit', 12, where), tasks: list(from, 'tasks', 1, 6, where, (entry, at) => {
      const task = fields(entry, at)
      return {
        label: text(task, 'label', 28, at), start: number(task, 'start', at, 0, 1_000), length: number(task, 'length', at, 0.1, 1_000),
        critical: task.critical === true, ...timing(task, at),
      }
    }) }
    case 'decision': return { layout, question: text(from, 'question', 90, where), branches: list(from, 'branches', 2, 3, where, (entry, at) => {
      const branch = fields(entry, at)
      return { answer: text(branch, 'answer', 20, at), outcome: text(branch, 'outcome', 80, at), ...timing(branch, at) }
    }) }
    case 'question': return { layout, prompt: text(from, 'prompt', 120, where), options: list(from, 'options', 0, 4, where, words(70)) }
  }
}

/** Reads a plan from storage or a model's reply. Unknown fields are dropped. */
export function readPlan(value: unknown): VideoPlan {
  const from = fields(value, 'plan')
  const seen = new Set<string>()
  return {
    version: 1,
    title: text(from, 'title', 120, 'plan'),
    language: text(from, 'language', 12, 'plan'),
    palette: choice(from, 'palette', COVER_PALETTE_IDS, 'plan'),
    voice: text(from, 'voice', 40, 'plan', false) || null,
    sayings: from.sayings === undefined ? [] : list(from, 'sayings', 0, MAX_SAYINGS, 'plan', (entry, where) => {
      const saying = fields(entry, where)
      return { written: text(saying, 'written', 60, where), spoken: text(saying, 'spoken', 120, where) }
    }),
    scenes: list(from, 'scenes', 1, MAX_SCENES, 'plan', (entry, where) => {
      const scene = fields(entry, where)
      const id = text(scene, 'id', 40, where)
      if (seen.has(id)) throw new PlanError(`${where}.id is used twice`)
      seen.add(id)
      const recording = scene.recording === undefined || scene.recording === null ? undefined : fields(scene.recording, `${where}.recording`)
      const doubts = scene.doubts === undefined ? [] : list(scene, 'doubts', 0, MAX_DOUBTS, where, words(40))
      return {
        ...(recording ? { recording: {
          cid: text(recording, 'cid', 64, `${where}.recording`),
          said: text(recording, 'said', MAX_NARRATION, `${where}.recording`),
          cuts: list(recording, 'cuts', 2, 200, `${where}.recording`, (cut, at) => number({ cut }, 'cut', at, 0, 3_600)),
        } } : {}),
        id, title: text(scene, 'title', 60, where), narration: text(scene, 'narration', MAX_NARRATION, where),
        ...(doubts.length ? { doubts } : {}),
        locked: scene.locked === true, picture: readPicture(scene.picture, `${where}.picture`),
      }
    }),
  }
}
