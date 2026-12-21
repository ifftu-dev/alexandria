import type { GoalTemplate } from '@/types'

// Goal and skill setup after onboarding, on top of the shell fixture.
// `?goalSetup=` picks a learner: `returning` (an adult who already holds
// Sorting, with the shell's two saved goals) or `child` (ten years old, so
// the young variant shows: school work, no job roles). Claimed skills are
// recorded on `window.goalSetupFixture.calls` and then count as held.

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>
const SCENARIOS = ['returning', 'child'] as const

const DID = 'did:fixture:motion'
const school: GoalTemplate = { id: 'template-grade-5', kind: 'curriculum', key: 'cbse-5', label: 'CBSE — Grade 5', board: 'CBSE', grade: '5', skill_ids: ['skill-sorting'], ratified: true }
const exam: GoalTemplate = { id: 'template-olympiad', kind: 'exam', key: 'olympiad', label: 'Maths olympiad', skill_ids: ['skill-searching'], ratified: true }
const job: GoalTemplate = { id: 'template-data-engineer', kind: 'job_role', key: 'data-engineer', label: 'Data engineer', skill_ids: ['skill-searching'], ratified: true }

export function withGoalSetup(inner: Invoke, scenario: string | null): Invoke {
  if (!SCENARIOS.includes(scenario as typeof SCENARIOS[number])) return inner
  const born = `${new Date().getFullYear() - (scenario === 'child' ? 10 : 30)}-01-01`
  const held = new Set(['skill-sorting'])
  const calls: Record<string, unknown>[] = []
  Object.assign(window, { goalSetupFixture: { calls } })
  return async (command, args) => {
    switch (command) {
      case 'get_account_status': return { roles: ['learner'], birthdate: born, is_minor: scenario === 'child', activation_state: 'active' }
      case 'get_local_did': return DID
      case 'list_goal_templates': return [job, exam, school]
      case 'list_subjects': return []
      case 'list_credentials':
        return args?.subject === DID ? [...held].map((skillId) => ({ credentialSubject: { id: DID, skillId } })) : []
      case 'bootstrap_confirm': {
        calls.push({ ...args })
        const ids = (args?.skillIds as string[] | undefined) ?? []
        for (const id of ids) held.add(id)
        return ids.length
      }
      case 'resolve_goal': {
        const input = args?.input as { kind: string, key?: string, board?: string, grade?: string }
        const template = [job, exam, school].find((entry) => entry.key === input.key || (input.kind === 'curriculum' && entry.kind === 'curriculum'))
        return { label: template?.label ?? 'Goal', goal_skill_ids: template?.skill_ids ?? [], suggestions: [], resolution_provenance: 'template', taxonomy_version: 'fixture' }
      }
    }
    return inner(command, args)
  }
}
