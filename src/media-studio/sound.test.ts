import { describe, expect, it } from 'vitest'
import { cutSentences, readWav, slices, spokenAs, writeWav } from './sound'

const RATE = 8_000
/** Seconds of tone (positive) and silence (negative). */
function sound(...parts: number[]) {
  const samples = parts.flatMap(seconds => Array.from({ length: Math.round(Math.abs(seconds) * RATE) }, (_, i) => (seconds > 0 ? 0.5 * Math.sin(i / 3) : 0)))
  return { samples: Float32Array.from(samples), sampleRate: RATE }
}

describe('Studio sound', () => {
  it('reads back the file it wrote', () => {
    const clip = { samples: Float32Array.from([0, 0.5, -0.5, 2]), sampleRate: RATE }
    const back = readWav(writeWav(clip).buffer)
    expect(back.sampleRate).toBe(RATE)
    expect([...back.samples].map(v => Number(v.toFixed(3)))).toEqual([0, 0.5, -0.5, 1])
    expect(() => readWav(new ArrayBuffer(50))).toThrow()
  })

  it('cuts at the longest pauses and drops the silence around the reading', () => {
    const cuts = cutSentences(sound(-1, 1, -0.2, 1, -0.6, 2, -0.5, 1, -2), ['First, in two parts.', 'Second.', 'Third.'])
    expect(cuts).toHaveLength(4)
    for (const [i, at] of [0.94, 3.5, 6.05, 7.36].entries()) expect(cuts[i]).toBeCloseTo(at, 1)
  })

  it('places a cut by length where two sentences were run together', () => {
    const cuts = cutSentences(sound(4, -0.5, 2), ['aaaaaaaaaa', 'aaaaaaaaaa', 'aaaaaaaaaa'])
    expect(cuts).toHaveLength(4)
    expect(cuts[1]).toBeCloseTo(2.2, 0)
    expect(cuts[2]).toBeCloseTo(4.25, 1)
  })

  it('gives one clip for each sentence, even of silence', () => {
    const quiet = sound(-2)
    expect(slices(quiet, cutSentences(quiet, ['One.', 'Two.']))).toHaveLength(2)
  })

  it('says a name the way the author wrote it, and only whole words', () => {
    const sayings = [{ written: 'EAC', spoken: 'E A C' }, { written: 'C++', spoken: 'see plus plus' }]
    expect(spokenAs('EAC in C++, not EACH.', sayings)).toBe('E A C in see plus plus, not EACH.')
  })
})
