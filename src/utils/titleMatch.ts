// How well typed text finds a title, for the palette's two lists.

/**
 * Text as it is compared: one case, no accents. Only the accents of Latin,
 * Greek and Cyrillic go; the marks of Hindi, Bengali, Telugu, Arabic and Urdu
 * are letters there.
 */
const plain = (text: string) =>
  text.normalize('NFKD').toLocaleLowerCase().replace(/[\u0300-\u036f]/g, '').replace(/\s+/g, ' ').trim()

/** A row found in its text or by meaning rather than its title sorts here. */
export const FOUND_ELSEWHERE = 4.5
/** Letters further apart than this, for each one typed, are a coincidence. */
const LOOSEST = 2

/**
 * Lower is better, null is no match: the whole title, its start, the start of
 * a word, inside a word, every word somewhere in the title or `words`, and
 * last the letters in order with the fewest skipped.
 */
export function matchTitle(query: string, title: string, words = ''): number | null {
  const q = plain(query)
  const name = plain(title)
  if (!q) return null
  if (name === q) return 0
  if (name.startsWith(q)) return 1
  if (name.includes(q)) return startsWord(name, q) ? 2 : 3
  const all = `${name} ${plain(words)}`
  if (q.split(' ').every(word => all.includes(word))) return 4

  const letters = [...q.replace(/ /g, '')]
  if (letters.length < 2) return null
  let skipped = 0
  let from = [...name].findIndex((letter, i, chars) => letter === letters[0] && (i === 0 || /[^\p{L}\p{N}\p{M}]/u.test(chars[i - 1]!)))
  if (from < 0) return null
  const chars = [...name]
  for (const letter of letters.slice(1)) {
    const next = chars.indexOf(letter, from + 1)
    if (next < 0) return null
    skipped += next - from - 1
    from = next
  }
  return skipped <= letters.length * LOOSEST ? 5 + skipped : null
}

function startsWord(name: string, q: string): boolean {
  for (let at = name.indexOf(q); at >= 0; at = name.indexOf(q, at + 1)) {
    if (/[^\p{L}\p{N}\p{M}]/u.test(name[at - 1] ?? ' ')) return true
  }
  return false
}
