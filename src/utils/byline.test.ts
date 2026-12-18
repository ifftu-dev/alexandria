import { describe, expect, it } from 'vitest'
import { bylineFor, courseTeamNames, personName, profilePath, type BylineLabels } from './byline'

const labels: BylineLabels = {
  fallback: 'Instructor',
  pair: (first, second) => `${first} and ${second}`,
  more: (first, count) => `${first} +${count}`,
  list: names => names.join(', '),
}

const asha = { did: 'did:peer:4zQmAsha', display_name: 'Asha Rao', username: 'asha' }
const tom = { did: 'did:peer:4zQmTom', display_name: 'Tom Lee', username: 'tom' }
const kim = { did: 'did:peer:4zQmKim', display_name: null, username: 'kim' }

describe('bylineFor', () => {
  it('names one person', () => {
    expect(bylineFor([asha], labels)).toEqual({ text: 'Asha Rao', full: 'Asha Rao', count: 1, named: 1 })
  })

  it('names two people as a pair', () => {
    expect(bylineFor([asha, tom], labels).text).toBe('Asha Rao and Tom Lee')
  })

  it('names the lead and counts the rest from three people on, listing everyone in full', () => {
    const line = bylineFor([asha, tom, kim], labels)
    expect(line.text).toBe('Asha Rao +2')
    expect(line.full).toBe('Asha Rao, Tom Lee, @kim')
    expect(line.count).toBe(3)
  })

  it('falls back to the @username when there is no display name', () => {
    expect(bylineFor([kim], labels).text).toBe('@kim')
  })

  it('uses the neutral label, never an identifier, when nothing names someone', () => {
    const unnamed = { did: 'did:peer:4zQmNobody', display_name: '  ', username: null }
    expect(bylineFor([unnamed], labels).text).toBe('Instructor')
    expect(bylineFor([asha, unnamed], labels).full).toBe('Asha Rao, Instructor')
    expect(bylineFor([asha, unnamed], labels).named).toBe(1)
    expect(bylineFor([null, undefined], labels)).toEqual({ text: 'Instructor', full: 'Instructor', count: 0, named: 0 })
    const stakeOnly = { did: null, display_name: null, username: null }
    expect(bylineFor([stakeOnly], labels).text).not.toMatch(/did:|stake/)
  })

  it('prefers a fresher name known for the same DID', () => {
    const fresh = (did: string) => (did === asha.did ? { displayName: 'Asha R.', username: null } : null)
    expect(bylineFor([asha, tom], labels, fresh).text).toBe('Asha R. and Tom Lee')
    const freshHandle = (did: string) => (did === kim.did ? { displayName: null, username: 'kim_new' } : null)
    expect(bylineFor([kim], labels, freshHandle).text).toBe('@kim_new')
  })
})

describe('personName and profilePath', () => {
  it('reads a snapshot without a DID, as classroom members carry', () => {
    expect(personName({ display_name: 'Tom Lee' })).toBe('Tom Lee')
    expect(personName(null)).toBeNull()
  })

  it('links by DID, else by username, else nowhere', () => {
    expect(profilePath(asha)).toBe('/u/did:peer:4zQmAsha')
    expect(profilePath({ username: '@kim' })).toBe('/u/kim')
    expect(profilePath({ display_name: 'Tom Lee' })).toBeNull()
  })
})

describe('courseTeamNames', () => {
  it('lists the owner then co-instructors, skipping anyone unnamed', () => {
    const course = {
      creator_did: 'did:peer:4zQmAsha',
      author_name: 'Asha Rao',
      co_instructors: [{ did: 'did:peer:4zQmTom', display_name: null, username: 'tom' }, { did: 'did:peer:4zQmX' }],
    }
    expect(courseTeamNames(course)).toEqual(['Asha Rao', '@tom'])
    expect(courseTeamNames({ author_name: null })).toEqual([])
  })
})
