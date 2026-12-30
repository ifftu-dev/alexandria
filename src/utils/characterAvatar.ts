import type { Avatar } from '@/types'

/**
 * Character avatars: an animal with a coat, a background and a finishing touch.
 *
 * A character is stored in the `seed` of a `folio` avatar as
 * `char-v1-<creature>-<sky>-<coat>-<touch>`, each part an index into the lists
 * below. A build that doesn't know the version draws the seed as Folio artwork.
 * Saved seeds point into these lists, so their order and length are fixed:
 * changing either needs a new version.
 */
export const CREATURES = ['fox', 'owl', 'frog', 'cat', 'panda', 'rabbit', 'bear', 'otter'] as const
export const SKIES = [
  { id: 'gold', color: '#ffda96' },
  { id: 'lavender', color: '#bdb8ff' },
  { id: 'mint', color: '#98ddcc' },
  { id: 'blush', color: '#ffd0cd' },
  { id: 'blue', color: '#9fcdfb' },
  { id: 'peach', color: '#ffd789' },
  { id: 'sage', color: '#c9d99c' },
  { id: 'pink', color: '#efb7db' },
] as const
export const COATS = [
  { id: 'apricot', color: '#ed8143' },
  { id: 'lilac', color: '#a479bc' },
  { id: 'moss', color: '#82b953' },
  { id: 'honey', color: '#e8a84e' },
  { id: 'cream', color: '#fffcf0' },
  { id: 'shell', color: '#f4dbcd' },
  { id: 'cinnamon', color: '#b37550' },
  { id: 'hazel', color: '#ad8561' },
] as const
export const TOUCHES = ['none', 'glasses', 'sprout', 'beret', 'explorer'] as const

export interface Character {
  creature: number
  sky: number
  coat: number
  touch: number
}

/** One good-looking starting point per creature. */
export const STARTER_CHARACTERS: readonly Character[] = [
  { creature: 0, sky: 1, coat: 0, touch: 1 },
  { creature: 1, sky: 0, coat: 1, touch: 2 },
  { creature: 2, sky: 4, coat: 2, touch: 4 },
  { creature: 3, sky: 2, coat: 3, touch: 0 },
  { creature: 4, sky: 3, coat: 4, touch: 0 },
  { creature: 5, sky: 7, coat: 5, touch: 3 },
  { creature: 6, sky: 6, coat: 6, touch: 2 },
  { creature: 7, sky: 1, coat: 7, touch: 4 },
]

const SEED_RE = /^char-v1-([0-7])-([0-7])-([0-7])-([0-4])$/

export function characterSeed({ creature, sky, coat, touch }: Character): string {
  return `char-v1-${creature}-${sky}-${coat}-${touch}`
}

/** The character a seed holds, or null for anything but an exact, in-range v1 seed. */
export function parseCharacterSeed(seed: string): Character | null {
  const match = SEED_RE.exec(seed)
  if (!match) return null
  return { creature: Number(match[1]), sky: Number(match[2]), coat: Number(match[3]), touch: Number(match[4]) }
}

/** Only a stored seed can be a character; a name or DID used as a fallback never is. */
export function avatarCharacter(avatar: Avatar | null | undefined): Character | null {
  return avatar?.kind === 'folio' ? parseCharacterSeed(avatar.value.seed) : null
}

const pick = (length: number) => Math.floor(Math.random() * length)

export function randomCharacter(): Character {
  return { creature: pick(CREATURES.length), sky: pick(SKIES.length), coat: pick(COATS.length), touch: pick(TOUCHES.length) }
}

/** Seeds of `count` different starter creatures, in random order. */
export function starterSeeds(count: number): string[] {
  const left = [...STARTER_CHARACTERS]
  return Array.from({ length: Math.min(count, left.length) }, () => characterSeed(left.splice(pick(left.length), 1)[0]!))
}
