import { describe, expect, it } from 'vitest'
import type { Scene } from './model'
import { revealAt, sentences, timeline, webVtt } from './timing'

const scene = (id: string, narration: string): Scene => ({ id, title: id, narration, locked: false, picture: { layout: 'title', heading: id, detail: '' } })

describe('sentences', () => {
  it('splits Latin, Hindi, Urdu and Chinese narration', () => {
    expect(sentences('It cost $22,500. Was that 0.8? Yes!', 'en')).toEqual(['It cost $22,500.', 'Was that 0.8?', 'Yes!'])
    expect(sentences('यह पहला है। यह दूसरा है।', 'hi')).toHaveLength(2)
    expect(sentences('یہ پہلا ہے۔ یہ دوسرا ہے۔', 'ur')).toHaveLength(2)
    expect(sentences('这是第一句。这是第二句。', 'zh')).toHaveLength(2)
  })
})

describe('timeline', () => {
  const placed = timeline([scene('a', 'One. Two.'), scene('b', 'Three.')], [[1, 2], [3]], 'en')

  it('starts each sentence when the one before it has been said', () => {
    const [first, second] = placed
    expect(first!.cues[1]! - first!.cues[0]!).toBeGreaterThan(1)
    expect(second!.start).toBe(first!.duration)
  })

  it('shows each caption exactly while its sentence is spoken', () => {
    const captions = placed.flatMap(t => t.captions)
    expect(captions.map(c => c.text)).toEqual(['One.', 'Two.', 'Three.'])
    expect(captions.map(c => +(c.end - c.start).toFixed(6))).toEqual([1, 2, 3])
  })

  it('breaks a long sentence into captions that cover all of it', () => {
    const long = 'If that continues, a forty-five thousand dollar project will cost fifty-six thousand two hundred and fifty dollars in the end.'
    const captions = timeline([scene('a', long)], [[10]], 'en')[0]!.captions
    expect(captions.length).toBe(2)
    expect(captions.map(c => c.text).join(' ')).toBe(long)
    expect(captions[1]!.end - captions[0]!.start).toBeCloseTo(10)
  })
})

describe('revealAt', () => {
  it('follows the named sentence, and never one that is not there', () => {
    expect(revealAt([1, 5, 9], 0, 1, 2)).toBe(5)
    expect(revealAt([1, 5, 9], 0, 1, 12)).toBe(9)
  })

  it('spreads items over the narration in order', () => {
    const times = [0, 1, 2, 3, 4].map(i => revealAt([1, 5, 9], i, 5))
    expect(times).toEqual([...times].sort((a, b) => a - b))
  })
})

describe('webVtt', () => {
  it('writes cues a player can read, with markup escaped', () => {
    const text = webVtt(timeline([scene('a', 'Is 3 < 4 & 5 > 4?')], [[61.5]], 'en'))
    expect(text).toBe('WEBVTT\n\n00:00:00.500 --> 00:01:02.000\nIs 3 &lt; 4 &amp; 5 &gt; 4?\n')
  })
})
