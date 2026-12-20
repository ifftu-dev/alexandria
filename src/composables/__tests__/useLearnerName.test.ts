import { describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: () => () => {} }))
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => (key === 'common.people.someLearner' ? 'A learner' : key) }) }))

import { useLearnerName } from '@/composables/useLearnerName'

const NAMED = 'did:key:z6MkNamed'
const HANDLE_ONLY = 'did:key:z6MkHandleOnly'
const UNKNOWN = 'did:key:z6MkUnknown'

describe('useLearnerName', () => {
  it('names a learner by display name, then @username, else a neutral label, and never by DID', async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === 'resolve_display_names') return { [NAMED]: 'Asha Rao' }
      if (command === 'resolve_profiles') return { [HANDLE_ONLY]: { username: 'mira', display_name: null } }
      return {}
    })
    const learner = useLearnerName()
    expect(learner.of(NAMED)).toBe('A learner')

    await learner.ensure(NAMED, HANDLE_ONLY, UNKNOWN, null, undefined)

    expect(learner.of(NAMED)).toBe('Asha Rao')
    expect(learner.of(HANDLE_ONLY)).toBe('@mira')
    expect(learner.of(UNKNOWN)).toBe('A learner')
    expect(learner.of(null)).toBe('A learner')
    for (const did of [NAMED, HANDLE_ONLY, UNKNOWN]) expect(learner.of(did)).not.toContain('did:')
  })

  it('falls back to the neutral label when the lookup fails', async () => {
    invoke.mockRejectedValue(new Error('offline'))
    const learner = useLearnerName()
    await learner.ensure('did:key:z6MkOffline')
    expect(learner.of('did:key:z6MkOffline')).toBe('A learner')
  })
})
