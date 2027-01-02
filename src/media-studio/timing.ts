import type { Scene } from './model'

/** Silence after each sentence and around each scene, in seconds. */
export const SENTENCE_GAP = 0.28
export const SCENE_LEAD = 0.5
export const SCENE_TAIL = 0.9

export interface Caption { start: number, end: number, text: string }

/** One scene placed on the clock. `cues` are its sentences' starts, from the scene's own start. */
export interface SceneTiming { start: number, duration: number, cues: number[], captions: Caption[] }

/** Splits narration into the sentences that are voiced, captioned and used as cues. */
export function sentences(narration: string, language: string): string[] {
  const segmenter = new Intl.Segmenter(language, { granularity: 'sentence' })
  const out: string[] = []
  for (const { segment } of segmenter.segment(narration)) {
    const clean = segment.replace(/\s+/gu, ' ').trim()
    if (clean) out.push(clean)
  }
  return out
}

/** Breaks a long sentence into caption-sized pieces, timed by their share of its letters. */
function pieces(sentence: string, language: string, max = 84): string[] {
  if ([...sentence].length <= max) return [sentence]
  const count = Math.ceil([...sentence].length / max)
  const target = [...sentence].length / count
  const out: string[] = []
  let line = ''
  for (const { segment } of new Intl.Segmenter(language, { granularity: 'word' }).segment(sentence)) {
    if (out.length < count - 1 && [...line].length + [...segment].length > target + 6 && /[\p{L}\p{N}]/u.test(segment)) {
      out.push(line.trim())
      line = ''
    }
    line += segment
  }
  if (line.trim()) out.push(line.trim())
  return out
}

/** Places every scene, given how long each of its sentences takes to say. */
export function timeline(scenes: readonly Scene[], spoken: readonly (readonly number[])[], language: string): SceneTiming[] {
  let clock = 0
  return scenes.map((scene, i) => {
    const said = sentences(scene.narration, language)
    const lengths = spoken[i] ?? []
    let at = SCENE_LEAD
    const cues: number[] = []
    const captions: Caption[] = []
    said.forEach((sentence, s) => {
      const length = lengths[s] ?? 0
      cues.push(at)
      const parts = pieces(sentence, language)
      const letters = parts.reduce((sum, part) => sum + [...part].length, 0)
      let from = at
      for (const part of parts) {
        const end = from + (length * [...part].length) / letters
        captions.push({ start: clock + from, end: clock + end, text: part })
        from = end
      }
      at += length + SENTENCE_GAP
    })
    const duration = at - SENTENCE_GAP + SCENE_TAIL
    const timing = { start: clock, duration, cues, captions }
    clock += duration
    return timing
  })
}

/** When item `index` of `count` comes on screen, from the scene's start. */
export function revealAt(cues: readonly number[], index: number, count: number, at?: number): number {
  if (!cues.length) return 0.3
  const cue = at === undefined ? Math.floor((index * cues.length) / Math.max(count, 1)) : Math.min(at, cues.length) - 1
  const sharing = at === undefined && count > cues.length ? (index % Math.ceil(count / cues.length)) * 0.45 : 0
  return (cues[cue] ?? 0) + sharing
}

function stamp(seconds: number): string {
  const ms = Math.round(seconds * 1000)
  const pad = (value: number, size = 2) => String(value).padStart(size, '0')
  return `${pad(Math.floor(ms / 3_600_000))}:${pad(Math.floor(ms / 60_000) % 60)}:${pad(Math.floor(ms / 1000) % 60)}.${pad(ms % 1000, 3)}`
}

export function webVtt(timings: readonly SceneTiming[]): string {
  const escape = (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
  const cues = timings.flatMap(scene => scene.captions).map(c => `${stamp(c.start)} --> ${stamp(c.end)}\n${escape(c.text)}\n`)
  return `WEBVTT\n\n${cues.join('\n')}`
}
