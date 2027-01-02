import { describe, expect, it } from 'vitest'
import { cueAt, pickTrack } from '../useVideoCaptions'

const track = (lang: string) => ({ lang, cid: lang })

describe('pickTrack', () => {
  const tracks = [track('en'), track('hi'), track('pt-BR')]
  it('takes the learner’s choice, then the app language, then the first', () => {
    expect(pickTrack(tracks, ['hi', 'en'])?.lang).toBe('hi')
    expect(pickTrack(tracks, ['te', 'hi'])?.lang).toBe('hi')
    expect(pickTrack(tracks, ['te'])?.lang).toBe('en')
    expect(pickTrack([], ['en'])).toBeNull()
  })
  it('accepts another region of the same language', () => {
    expect(pickTrack(tracks, ['pt-PT'])?.lang).toBe('pt-BR')
  })
})

describe('cueAt', () => {
  const cue = (start_ms: number, end_ms: number) => ({ start_ms, end_ms, text: '' })
  const cues = [cue(1000, 2000), cue(2000, 5000), cue(3000, 3500), cue(9000, 9500)]
  it('finds the cue on screen and nothing in the gaps', () => {
    const at = [0, 1000, 1999, 2000, 3200, 4000, 6000, 9499, 9500].map(ms => cueAt(cues, ms))
    expect(at).toEqual([-1, 0, 0, 1, 2, 1, -1, 3, -1])
  })
})
