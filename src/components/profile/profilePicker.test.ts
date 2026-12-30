import { expect, it } from 'vitest'

import { matchesQuery, nextTileIndex, sortForPicker, walletNumber } from './profilePicker'

const wallet = (id: string, display_name: string) => ({ id, display_name })

it('orders by name and never by the order the backend sent', () => {
  const wallets = [wallet('b2b2', 'river'), wallet('a1a1', 'River'), wallet('c3c3', 'Åsa'), wallet('d4d4', 'Learner 10'), wallet('e5e5', 'Learner 2')]
  const names = (list: typeof wallets) => sortForPicker(list, 'en').map(({ id }) => id)
  expect(names(wallets)).toEqual(['c3c3', 'e5e5', 'd4d4', 'a1a1', 'b2b2'])
  expect(names([...wallets].reverse())).toEqual(names(wallets))
})

it('finds by name or by number, ignoring case, accents and outer spaces', () => {
  const zoe = wallet('0000ac4e', 'Zoë Rao')
  expect(walletNumber(zoe)).toBe('AC4E')
  for (const query of ['', ' zoe ', 'RAO', 'ac4e', '#AC']) expect(matchesQuery(zoe, query), query).toBe(true)
  expect(matchesQuery(zoe, 'fern')).toBe(false)
  expect(matchesQuery(wallet('1', 'आशा'), 'आशा')).toBe(true)
})

// Three tiles, then a centred row of two.
const boxes = [
  { left: 0, top: 0, width: 100 }, { left: 100, top: 0, width: 100 }, { left: 200, top: 0, width: 100 },
  { left: 50, top: 200, width: 100 }, { left: 150, top: 200, width: 100 },
]

it('moves to the closest tile in the next row and stops at the edges', () => {
  expect(nextTileIndex(boxes, 2, 'ArrowDown', false)).toBe(4)
  expect(nextTileIndex(boxes, 3, 'ArrowUp', false)).toBe(0)
  expect(nextTileIndex(boxes, 0, 'ArrowUp', false)).toBeNull()
  expect(nextTileIndex(boxes, 4, 'ArrowDown', false)).toBeNull()
  expect(nextTileIndex(boxes, 2, 'ArrowRight', false)).toBe(3)
  expect(nextTileIndex(boxes, 0, 'ArrowLeft', false)).toBeNull()
})

it('mirrors left and right in right-to-left text', () => {
  expect(nextTileIndex(boxes, 1, 'ArrowLeft', true)).toBe(2)
  expect(nextTileIndex(boxes, 1, 'ArrowRight', true)).toBe(0)
})
