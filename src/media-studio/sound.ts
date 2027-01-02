import type { Clip } from './encode'
import type { Saying } from './model'

/** Reads the 16-bit mono WAV files Studio's voices and recordings are kept as. */
export function readWav(bytes: ArrayBuffer): Clip {
  const view = new DataView(bytes)
  const tag = (at: number) => String.fromCharCode(view.getUint8(at), view.getUint8(at + 1), view.getUint8(at + 2), view.getUint8(at + 3))
  if (bytes.byteLength < 44 || tag(0) !== 'RIFF' || tag(36) !== 'data') throw new Error('not a sound Studio made')
  const count = Math.min(view.getUint32(40, true), bytes.byteLength - 44) >> 1
  const samples = new Float32Array(count)
  for (let i = 0; i < count; i++) samples[i] = view.getInt16(44 + i * 2, true) / 32_767
  return { samples, sampleRate: view.getUint32(24, true) }
}

export function writeWav({ samples, sampleRate }: Clip): Uint8Array<ArrayBuffer> {
  const bytes = new ArrayBuffer(44 + samples.length * 2)
  const view = new DataView(bytes)
  const tag = (at: number, text: string) => [...text].forEach((letter, i) => view.setUint8(at + i, letter.charCodeAt(0)))
  tag(0, 'RIFF'); view.setUint32(4, 36 + samples.length * 2, true)
  tag(8, 'WAVEfmt '); view.setUint32(16, 16, true)
  view.setUint16(20, 1, true); view.setUint16(22, 1, true)
  view.setUint32(24, sampleRate, true); view.setUint32(28, sampleRate * 2, true)
  view.setUint16(32, 2, true); view.setUint16(34, 16, true)
  tag(36, 'data'); view.setUint32(40, samples.length * 2, true)
  samples.forEach((sample, i) => view.setInt16(44 + i * 2, Math.round(Math.max(-1, Math.min(1, sample)) * 32_767), true))
  return new Uint8Array(bytes)
}

const FRAME = 0.02
/** Shorter silences belong to speech: the stop in "stop", a breath. */
const PAUSE = 0.16
/** Kept on each side of a cut, so no word loses its edge. */
const EDGE = 0.06

/**
 * Cuts a recording into its sentences at the longest pauses, and drops the
 * silence at both ends. Returns where each sentence starts and, last, where
 * the recording ends, in seconds. Where a reader ran two sentences together
 * the cut goes where their lengths in letters put it.
 */
export function cutSentences({ samples, sampleRate }: Clip, sentences: readonly string[]): number[] {
  const size = Math.max(1, Math.round(sampleRate * FRAME))
  const levels: number[] = []
  for (let from = 0; from < samples.length; from += size) {
    let sum = 0
    const to = Math.min(from + size, samples.length)
    for (let i = from; i < to; i++) sum += samples[i]! ** 2
    levels.push(Math.sqrt(sum / (to - from)))
  }
  const loud = [...levels].sort((a, b) => a - b)[Math.floor(levels.length * 0.95)] ?? 0
  const quiet = Math.max(loud * 0.08, 0.002)
  const first = levels.findIndex(level => level > quiet)
  const length = samples.length / sampleRate
  if (first < 0) return [0, ...sentences.slice(1).map(() => length), length]
  let last = levels.length - 1
  while (levels[last]! <= quiet) last--
  const start = Math.max(0, first * FRAME - EDGE)
  const end = Math.min(length, (last + 1) * FRAME + EDGE)

  const pauses: { at: number, length: number }[] = []
  for (let i = first; i <= last; i++) {
    let silent = i
    while (silent <= last && levels[silent]! <= quiet) silent++
    const spell = (silent - i) * FRAME
    if (spell >= PAUSE) pauses.push({ at: (i + silent) * FRAME / 2, length: spell })
    i = Math.max(i, silent)
  }
  const letters = sentences.map(sentence => [...sentence].length)
  const total = letters.reduce((sum, count) => sum + count, 0) || 1
  const expected: number[] = []
  let said = 0
  for (const count of letters.slice(0, -1)) {
    said += count
    expected.push(start + (end - start) * said / total)
  }
  const cuts = pauses.sort((a, b) => b.length - a.length).slice(0, expected.length).map(pause => pause.at)
  const missing = [...expected]
  for (const cut of cuts) {
    const nearest = missing.reduce((best, at, i) => (Math.abs(at - cut) < Math.abs(missing[best]! - cut) ? i : best), 0)
    missing.splice(nearest, 1)
  }
  return [start, ...[...cuts, ...missing].sort((a, b) => a - b), end]
}

/** One clip for each sentence between the cuts. */
export function slices(clip: Clip, cuts: readonly number[]): Clip[] {
  return cuts.slice(0, -1).map((from, i) => ({
    samples: clip.samples.slice(Math.round(from * clip.sampleRate), Math.round(cuts[i + 1]! * clip.sampleRate)),
    sampleRate: clip.sampleRate,
  }))
}

/** Letters a second of unhurried narration, for a length before anything is voiced. */
const PACE: Record<string, number> = { zh: 4.2 }
export const expectedSeconds = (sentence: string, language: string) => Math.max(0.8, [...sentence].length / (PACE[language.split('-')[0]!] ?? 14))

/** The sentence as the voice should read it. */
export function spokenAs(sentence: string, sayings: readonly Saying[]): string {
  return sayings.reduce((text, { written, spoken }) => {
    const word = written.replace(/[.*+?^${}()|[\]\\]/gu, '\\$&')
    return text.replace(new RegExp(`(?<![\\p{L}\\p{N}])${word}(?![\\p{L}\\p{N}])`, 'gu'), () => spoken)
  }, sentence)
}
