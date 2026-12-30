import type { ProfileSummary } from '@/types'
import { folioSerial } from '@/utils/profileAvatar'

/** Above this many wallets the picker offers a find field. */
export const FIND_THRESHOLD = 5

type PickerProfile = Pick<ProfileSummary, 'id' | 'display_name'>

/**
 * The number shown on a wallet's tile, which tells apart wallets that share a
 * name. It comes from the wallet's id, not its picture: people can pick the same
 * character, and changing a picture must not change the number.
 */
export function walletNumber(profile: Pick<ProfileSummary, 'id'>): string {
  return folioSerial(profile.id)
}

/**
 * Picker order. The backend lists the most recently unlocked wallet first,
 * which would show anyone at the device who used it last, so order by name.
 */
export function sortForPicker<T extends PickerProfile>(profiles: readonly T[], locale: string): T[] {
  const { compare } = new Intl.Collator(locale, { numeric: true, sensitivity: 'base' })
  return [...profiles].sort((a, b) => compare(a.display_name, b.display_name) || (a.id < b.id ? -1 : 1))
}

function fold(text: string): string {
  return text.normalize('NFKD').replace(/[\u0300-\u036f]/g, '').toLowerCase()
}

/** Match on name or number, ignoring case and Latin accents. */
export function matchesQuery(profile: PickerProfile, query: string): boolean {
  return fold(`${profile.display_name} #${walletNumber(profile)}`).includes(fold(query.trim()))
}

export interface TileBox {
  left: number
  top: number
  width: number
}

/**
 * Index an arrow key moves to in a wrapped, centred grid, or null when there is
 * no tile in that direction. Up and Down pick the closest tile in the next row,
 * since a short last row does not line up with the columns above it.
 */
export function nextTileIndex(boxes: readonly TileBox[], from: number, key: string, rtl: boolean): number | null {
  const current = boxes[from]
  if (!current) return null
  if (key === 'ArrowLeft' || key === 'ArrowRight') {
    const next = from + ((key === 'ArrowRight') !== rtl ? 1 : -1)
    return boxes[next] ? next : null
  }
  if (key !== 'ArrowUp' && key !== 'ArrowDown') return null
  const rows = [...new Set(boxes.map(box => box.top))].sort((a, b) => a - b)
  const row = rows[rows.indexOf(current.top) + (key === 'ArrowDown' ? 1 : -1)]
  if (row === undefined) return null
  const centre = (box: TileBox) => box.left + box.width / 2
  let closest: number | null = null
  let distance = Infinity
  boxes.forEach((box, index) => {
    const gap = Math.abs(centre(box) - centre(current))
    if (box.top === row && gap < distance) {
      closest = index
      distance = gap
    }
  })
  return closest
}
