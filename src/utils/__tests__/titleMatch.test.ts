import { expect, test } from 'vitest'
import { FOUND_ELSEWHERE, matchTitle } from '@/utils/titleMatch'

const ranked = (query: string, titles: string[]) => titles
  .map(title => [title, matchTitle(query, title)] as const)
  .filter(([, score]) => score !== null)
  .sort((a, b) => a[1]! - b[1]!)
  .map(([title]) => title)

test('a whole title leads, then its start, a word in it, the inside of a word and the letters in order', () => {
  expect(ranked('sort', ['Assorted', 'Selection of ripe tomatoes', 'Merge sort', 'Sorting', 'Sort', 'Graphs']))
    .toEqual(['Sort', 'Sorting', 'Merge sort', 'Assorted'])
  expect(ranked('msrt', ['Merge sort', 'Merging runs', 'Mosaic art'])[0]).toBe('Merge sort')
})

test('words may come in any order and from the other words for a title', () => {
  expect(matchTitle('sort merge', 'Merge sort')).toBe(4)
  expect(matchTitle('dark', 'Change theme…', 'dark light appearance')).toBe(4)
  expect(matchTitle('dark', 'Change theme…')).toBeNull()
})

test('letters far apart are not a match, and a loose match follows one found in the text', () => {
  expect(matchTitle('ge', 'Goals for the whole family and everyone')).toBeNull()
  expect(matchTitle('mrgsrt', 'Merge sort')).toBeGreaterThan(FOUND_ELSEWHERE)
})

test('accents do not matter, and the vowel signs of Indian scripts do', () => {
  expect(matchTitle('algebre', 'Algèbre')).toBe(0)
  expect(matchTitle('की', 'का')).toBeNull()
  expect(matchTitle('नोट', 'मेरी नोटबुक')).toBe(2)
})
