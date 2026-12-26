import { expect, it } from 'vitest'
import { learnerCodes } from './learnerCode'

it('names each address by its last four characters', () => {
  expect([...learnerCodes(['did:key:z6MkaaaaQ7wF', 'did:key:z6MkbbbbR2tK']).values()]).toEqual(['Q7wF', 'R2tK'])
})

it('lengthens only the codes that would look the same', () => {
  const codes = learnerCodes(['did:key:z6MkAxQ7wF', 'did:key:z6MkByQ7wF', 'did:key:z6MkCCR2tK'])
  expect([...codes.values()]).toEqual(['xQ7wF', 'yQ7wF', 'R2tK'])
})

it('gives one learner enrolled twice one code', () => {
  expect(learnerCodes(['did:key:z6MkaaaaQ7wF', 'did:key:z6MkaaaaQ7wF']).get('did:key:z6MkaaaaQ7wF')).toBe('Q7wF')
})
