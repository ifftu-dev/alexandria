import { describe, expect, it } from 'vitest'

import {
  avatarCharacter, characterSeed, COATS, CREATURES, parseCharacterSeed, randomCharacter, SKIES, starterSeeds, TOUCHES,
} from './characterAvatar'

describe('character avatar seeds', () => {
  it('reads back every character it can write', () => {
    for (let creature = 0; creature < CREATURES.length; creature++)
      for (let sky = 0; sky < SKIES.length; sky++)
        for (let coat = 0; coat < COATS.length; coat++)
          for (let touch = 0; touch < TOUCHES.length; touch++) {
            const character = { creature, sky, coat, touch }
            expect(parseCharacterSeed(characterSeed(character))).toEqual(character)
          }
  })

  it.each([
    '', 'char-v1-', 'char-v1-0-0-0', 'char-v1-0-0-0-0-0', 'char-v2-0-0-0-0', 'CHAR-v1-0-0-0-0',
    'char-v1-8-0-0-0', 'char-v1-0-8-0-0', 'char-v1-0-0-8-0', 'char-v1-0-0-0-5', 'char-v1-00-0-0-0', 'char-v1--1-0-0-0',
    ' char-v1-0-0-0-0', 'char-v1-0-0-0-0\n', 'char-v1-0-0-0-0"><script>', 'char-v1-٠-0-0-0', 'ax-0123456789abcdef',
  ])('refuses %j', (seed) => {
    expect(parseCharacterSeed(seed)).toBeNull()
  })

  it('keeps the meaning of saved v1 seeds', () => {
    expect(CREATURES).toEqual(['fox', 'owl', 'frog', 'cat', 'panda', 'rabbit', 'bear', 'otter'])
    expect(SKIES.map(sky => sky.id)).toEqual(['gold', 'lavender', 'mint', 'blush', 'blue', 'peach', 'sage', 'pink'])
    expect(COATS.map(coat => coat.id)).toEqual(['apricot', 'lilac', 'moss', 'honey', 'cream', 'shell', 'cinnamon', 'hazel'])
    expect(TOUCHES).toEqual(['none', 'glasses', 'sprout', 'beret', 'explorer'])
  })

  it('finds a character only in a stored seed', () => {
    expect(avatarCharacter({ kind: 'folio', value: { seed: 'char-v1-1-2-3-4' } })).toEqual({ creature: 1, sky: 2, coat: 3, touch: 4 })
    expect(avatarCharacter({ kind: 'emoji', value: 'char-v1-1-2-3-4' })).toBeNull()
    expect(avatarCharacter({ kind: 'identicon' })).toBeNull()
    expect(avatarCharacter(undefined)).toBeNull()
  })

  it('offers different creatures and only valid random characters', () => {
    const seeds = starterSeeds(4)
    expect(new Set(seeds.map(seed => parseCharacterSeed(seed)?.creature)).size).toBe(4)
    for (let i = 0; i < 200; i++) expect(parseCharacterSeed(characterSeed(randomCharacter()))).not.toBeNull()
  })
})
