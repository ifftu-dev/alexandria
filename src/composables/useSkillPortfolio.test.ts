import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { DerivedSkillState, VerifiableCredential } from '@/types'

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }))
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke: mocks.invoke }) }))
vi.mock('@/composables/useProfiles', () => ({ onProfileLocked: vi.fn() }))

const ME = 'did:key:me'
function vc(id: string, kind: string, skillId: string, level: number, subject = ME): VerifiableCredential {
  return {
    '@context': [], id, type: ['VerifiableCredential', kind], issuer: 'did:key:issuer', validFrom: '2026-12-01T00:00:00Z',
    credentialSubject: { id: subject, skillId, level, score: 1 }, proof: [],
  } as unknown as VerifiableCredential
}
function state(skillId: string, sources: string[]): DerivedSkillState {
  return { skill_id: skillId, level: 3, confidence: 0.5, trust_score: 0.5, unique_issuer_clusters: 1, active_evidence_count: sources.length, sources } as unknown as DerivedSkillState
}

let derived: DerivedSkillState[] = []
const credentials = [
  vc('vc-own', 'SelfAssertion', 'skill_sql', 2),
  vc('vc-course', 'FormalCredential', 'skill_http', 3),
  vc('vc-course-low', 'FormalCredential', 'skill_http', 1),
  vc('vc-other', 'FormalCredential', 'skill_http', 5, 'did:key:someone-else'),
]
beforeEach(() => {
  vi.resetModules()
  derived = [state('skill_sql', ['vc-own']), state('skill_http', ['vc-course', 'vc-course-low'])]
  mocks.invoke.mockReset().mockImplementation(async (command: string) => {
    switch (command) {
      case 'get_local_did': return ME
      case 'list_skills': return [{ id: 'skill_http', name: 'HTTP Lifecycle', bloom_level: 'analyze' }, { id: 'skill_sql', name: 'SQL', bloom_level: 'apply' }]
      case 'list_credentials': return credentials
      case 'list_credential_anchors': return []
      case 'list_derived_states': return derived
      case 'recompute_all': return derived.length
      default: throw new Error(`Unexpected command: ${command}`)
    }
  })
})

async function load() {
  const { useSkillPortfolio } = await import('./useSkillPortfolio')
  const portfolio = useSkillPortfolio()
  await portfolio.refresh()
  return portfolio
}

describe('useSkillPortfolio', () => {
  it('splits skills into verified and self-reported by the kind of credential behind them', async () => {
    const portfolio = await load()
    expect(portfolio.phase.value).toBe('ready')
    expect(portfolio.verified.value.map(s => s.skill_id)).toEqual(['skill_http'])
    expect(portfolio.selfReported.value.map(s => s.skill_id)).toEqual(['skill_sql'])
  })

  it('reads the earned level from the skill\'s own sources and the aim from the skill', async () => {
    const portfolio = await load()
    const http = portfolio.derived.value.find(s => s.skill_id === 'skill_http')!
    expect(portfolio.earnedRank(http)).toBe(3)
    expect(portfolio.aimRank('skill_http')).toBe(3)
    expect(portfolio.skillName('skill_http')).toBe('HTTP Lifecycle')
  })

  it('lists only credentials about this learner as held', async () => {
    const portfolio = await load()
    expect(portfolio.held.value.map(c => c.id)).toEqual(['vc-own', 'vc-course', 'vc-course-low'])
  })

  it('builds the skill summaries when none exist yet', async () => {
    derived = []
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'recompute_all') { derived = [state('skill_sql', ['vc-own'])]; return 1 }
      if (command === 'list_derived_states') return derived
      if (command === 'get_local_did') return ME
      if (command === 'list_skills' || command === 'list_credential_anchors') return []
      if (command === 'list_credentials') return credentials
      throw new Error(command)
    })
    const portfolio = await load()
    expect(mocks.invoke).toHaveBeenCalledWith('recompute_all')
    expect(portfolio.derived.value).toHaveLength(1)
  })

  it('reports a failed read as an error, not as an empty portfolio', async () => {
    mocks.invoke.mockImplementation(async (command: string) => {
      if (command === 'list_derived_states') throw new Error('database is locked')
      if (command === 'get_local_did') return ME
      if (command === 'list_skills' || command === 'list_credential_anchors') return []
      if (command === 'list_credentials') return credentials
      throw new Error(command)
    })
    const portfolio = await load()
    expect(portfolio.phase.value).toBe('error')
    expect(mocks.invoke).not.toHaveBeenCalledWith('recompute_all')
  })
})
