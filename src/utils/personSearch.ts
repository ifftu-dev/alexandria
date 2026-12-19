/**
 * Helpers for finding a person: what a pasted ID or link holds, whether a
 * query can be an exact @username, and the initials and hue of an avatar.
 */

const DID = /did:[a-z0-9]+:[A-Za-z0-9._%-]+(?::[A-Za-z0-9._%-]+)*/

/** The DID in a pasted ID or invite link, or null when there is none. */
export function extractDid(text: string): string | null {
  const trimmed = text.trim()
  if (!trimmed) return null
  let decoded = trimmed
  try { decoded = decodeURIComponent(trimmed) } catch { /* keep the text as typed */ }
  return DID.exec(decoded)?.[0] ?? null
}

/** The username a query names exactly, or null when it cannot be one (3–32 of a–z, 0–9, _). */
export function usernameQuery(text: string): string | null {
  const name = text.trim().replace(/^@/, '').toLowerCase()
  return /^[a-z0-9_]{3,32}$/.test(name) ? name : null
}

/** Up to two initials for an avatar. */
export function initialsOf(name: string): string {
  const words = name.replace(/^@/, '').trim().split(/\s+/).filter(Boolean)
  const letters = words.length > 1 ? [words[0]!, words[words.length - 1]!].map(w => [...w][0]) : [...(words[0] ?? '')].slice(0, 1)
  return letters.join('').toUpperCase() || '?'
}

/** A stable hue (0–359) for an avatar, from a DID or other key. */
export function hueOf(key: string): number {
  let h = 0
  for (const ch of key) h = (h * 31 + ch.charCodeAt(0)) >>> 0
  return h % 360
}
