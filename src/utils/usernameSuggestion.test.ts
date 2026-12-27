import { expect, it } from 'vitest'
import { suggestUsername, usernameDigits } from './usernameSuggestion'

it.each([
  ['Asha Rao', 'asha4821'],
  ['  Zoë  Müller ', 'zoe4821'],
  ['Øyvind', 'oyvind4821'],
  ['Łukasz', 'lukasz4821'],
  ['İpek', 'ipek4821'],
  ["D'Arcy Quinn", 'darcy4821'],
  ['Asha1994 Rao', 'asha4821'],
  ['J', 'j4821'],
  ['आशा राव', 'learner4821'],
  ['美玲', 'learner4821'],
  ['🙂', 'learner4821'],
  ['', ''],
  ['   ', ''],
])('suggests from the first name only: %s', (name, username) => {
  expect(suggestUsername(name, '4821')).toBe(username)
})

it('stays a valid username for a very long name', () => {
  const username = suggestUsername('a'.repeat(64), '4821')
  expect(username).toMatch(/^[a-z0-9_]{3,32}$/)
  expect(username.endsWith('4821')).toBe(true)
})

it('draws digits that do not look like a year of birth', () => {
  for (let i = 0; i < 500; i++) {
    const digits = usernameDigits()
    expect(digits).toMatch(/^\d{4}$/)
    expect(Number(digits)).toBeGreaterThanOrEqual(2100)
  }
})
