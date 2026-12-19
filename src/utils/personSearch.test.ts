import { describe, expect, it } from 'vitest'
import { extractDid, hueOf, initialsOf, usernameQuery } from './personSearch'

describe('person search helpers', () => {
  it('finds the DID in a pasted ID or link', () => {
    expect(extractDid('  did:peer:4zQmAbc:z6Mk ')).toBe('did:peer:4zQmAbc:z6Mk')
    expect(extractDid('https://example.org/u/did%3Apeer%3A4zQmXyz')).toBe('did:peer:4zQmXyz')
    expect(extractDid('alexandria://open?route=/u/did:peer:4zQmXyz')).toBe('did:peer:4zQmXyz')
    expect(extractDid('asha')).toBeNull()
    expect(extractDid('')).toBeNull()
  })

  it('treats only valid handles as exact usernames', () => {
    expect(usernameQuery('@Asha_R')).toBe('asha_r')
    expect(usernameQuery('as')).toBeNull()
    expect(usernameQuery('Asha Rao')).toBeNull()
  })

  it('draws initials and a stable hue', () => {
    expect(initialsOf('Asha Rao')).toBe('AR')
    expect(initialsOf('Mary Ann Lee')).toBe('ML')
    expect(initialsOf('@tom')).toBe('T')
    expect(initialsOf('  ')).toBe('?')
    expect(hueOf('did:peer:4a')).toBe(hueOf('did:peer:4a'))
    expect(hueOf('x')).toBeGreaterThanOrEqual(0)
  })
})
