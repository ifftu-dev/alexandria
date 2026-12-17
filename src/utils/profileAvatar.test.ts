import { describe, expect, it } from 'vitest'

import {
  buildFolioArtwork,
  folioPalette,
  folioSerial,
  generateAvatarSeed,
  resolveAvatarSeed,
} from './profileAvatar'

describe('profileAvatar (Prismatic Folio)', () => {
  it('generates distinct CSPRNG seeds', () => {
    const seeds = new Set(Array.from({ length: 40 }, () => generateAvatarSeed()))
    expect(seeds.size).toBe(40)
    for (const s of seeds) {
      expect(s).toMatch(/^ax-[0-9a-f]{16}$/)
    }
  })

  it('is deterministic for the same seed and varies across seeds', () => {
    const first = buildFolioArtwork('ax-9f4e2c1b8a70d3e1', 'square')
    const second = buildFolioArtwork('ax-9f4e2c1b8a70d3e1', 'square')
    expect(first).toEqual(second)
    expect(first.shapes.length).toBeGreaterThanOrEqual(4)
    expect(first.serial).toBe('D3E1')

    const other = buildFolioArtwork('ax-31d7b892e4f1a204', 'square')
    expect(other.palette).not.toEqual(first.palette)
  })

  it('supports square, card, and banner aspect ratios', () => {
    const sq = buildFolioArtwork('ax-0123456789abcdef', 'square')
    const card = buildFolioArtwork('ax-0123456789abcdef', 'card')
    const banner = buildFolioArtwork('ax-0123456789abcdef', 'banner')
    expect([sq.width, sq.height]).toEqual([100, 100])
    expect([card.width, card.height]).toEqual([100, 118])
    expect([banner.width, banner.height]).toEqual([320, 96])
    expect(folioPalette('ax-0123456789abcdef')).toEqual(sq.palette)
  })

  it('resolves seeds from folio avatars and falls back cleanly for legacy/peer profiles', () => {
    expect(resolveAvatarSeed({ kind: 'folio', value: { seed: 'ax-aabbccdd11223344' } }, 'fallback')).toBe(
      'ax-aabbccdd11223344',
    )
    expect(resolveAvatarSeed({ kind: 'identicon' }, 'did:key:z6MkExample')).toBe('did:key:z6MkExample')
    expect(folioSerial('did:key:z6MkExample')).toMatch(/^[0-9A-F]{4}$/)
  })
})
