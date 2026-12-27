/** Letters that do not split into a plain letter and an accent. */
const PLAIN_LETTERS: Record<string, string> = {
  ß: 'ss', æ: 'ae', œ: 'oe', ø: 'o', đ: 'd', ð: 'd', ħ: 'h', ı: 'i', ł: 'l', þ: 'th',
}
const MAX_LENGTH = 32
/** Used when the first name has no letters a username can hold. */
const FALLBACK = 'learner'

/** Four digits that never read as a year of birth. */
export function usernameDigits(): string {
  const [random] = crypto.getRandomValues(new Uint32Array(1))
  return String(2100 + (random! % 7900))
}

/**
 * A username to start from: the first name and `digits`. Usernames are public,
 * so the rest of the name, and any number typed with it, stay out.
 */
export function suggestUsername(displayName: string, digits: string): string {
  const [first] = displayName.trim().split(/\s+/)
  if (!first) return ''
  const letters = first
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[^a-z]/g, letter => PLAIN_LETTERS[letter] ?? '')
  return (letters.slice(0, MAX_LENGTH - digits.length) || FALLBACK) + digits
}
