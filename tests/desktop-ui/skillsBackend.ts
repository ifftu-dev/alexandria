// A learner with a real mix of skills for the Skills & Credentials page, the
// skill detail page, Home, Goals and the profile, inside the app shell. It
// wraps another fixture backend and answers the skill and credential
// commands from the bundled taxonomy; `empty` holds nothing earned.
import { atlasBackend } from './atlasBackend'
import type { DerivedSkillState, VerifiableCredential } from '@/types'

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>

const DID = 'did:fixture:motion'
const ACADEMY = 'did:fixture:academy'
const UNNAMED = 'did:fixture:unnamed-issuer'

// skill id, Bloom rank earned, score band 1-5, confidence, credential type, issuer
const HELD: Array<[string, number, number, number, string, string]> = [
  ['skill_sorting', 4, 5, 0.91, 'AssessmentCredential', ACADEMY],
  ['skill_javascript', 2, 4, 0.82, 'AssessmentCredential', ACADEMY],
  ['skill_html_css', 3, 4, 0.77, 'FormalCredential', UNNAMED],
  ['skill_big_o', 3, 3, 0.64, 'AssessmentCredential', ACADEMY],
  ['skill_stakeholder_comm', 2, 3, 0.58, 'AttestationCredential', ACADEMY],
  ['skill_ci_cd', 1, 2, 0.41, 'SelfAssertion', DID],
  ['skill_sql', 0, 2, 0.35, 'SelfAssertion', DID],
  ['skill_accessibility', 5, 5, 0.88, 'FormalCredential', ACADEMY],
]
const GOALS = [
  { id: 'goal-frontend', label: 'Front-end developer', goal_skill_ids: ['skill_react'], created_at: '2026-11-01' },
  { id: 'goal-data', label: 'Data engineer', goal_skill_ids: ['skill_sql'], created_at: '2026-11-02' },
  { id: 'goal-devops', label: 'DevOps basics', goal_skill_ids: ['skill_ci_cd'], created_at: '2026-11-03' },
]
const PATHS: Record<string, string[]> = {
  skill_react: ['skill_html_css', 'skill_javascript', 'skill_typescript', 'skill_react'],
  skill_sql: ['skill_python', 'skill_db_design', 'skill_sql'],
  skill_ci_cd: ['skill_docker', 'skill_ci_cd'],
}
const COURSE_SKILLS = ['skill_sorting', 'skill_arrays', 'skill_big_o', 'skill_dp']

export function skillsBackend(base: Invoke, empty: boolean): Invoke {
  const atlas = atlasBackend(null)
  const held = empty ? [] : HELD
  const creds: VerifiableCredential[] = held.map(([skillId, level, , , type, issuer], i) => ({
    '@context': [], id: `vc-${skillId}`, type: ['VerifiableCredential', type], issuer,
    validFrom: `2026-1${i % 2}-0${(i % 8) + 1}T00:00:00Z`,
    credentialSubject: { id: DID, skillId, level, score: 0.6 + level * 0.07 },
    proof: [{ type: '', cryptosuite: '', created: '', verificationMethod: '', proofPurpose: '', proofValue: '' }],
  }))
  const derived: DerivedSkillState[] = held.map(([skillId, , band, confidence]) => ({
    subject: DID, skill_id: skillId, raw_score: band / 5, confidence, trust_score: Math.min(0.95, confidence + 0.06), level: band,
    evidence_mass: 1, unique_issuer_clusters: 1, active_evidence_count: 1, calculation_version: 'v1',
    sources: [`vc-${skillId}`], computed_at: '2026-12-10T00:00:00Z',
  }))
  const skillsById = new Map(atlas.skills.map(skill => [skill.id, skill]))
  const earned = new Map(held.map(([id, level]) => [id, level]))
  const withCourseSkills = <T>(course: T): T =>
    course && typeof course === 'object' && 'skill_ids' in course ? { ...course, skill_ids: COURSE_SKILLS } : course

  // The skill graph's remembered views, which the base fixture does not hold.
  const views: Record<string, string> = { 'ui.skill_graph_view': 'simple', 'ui.skill_graph_expanded_view': 'simple' }
  const viewEntry = (key: string) => ({ key, scope: 'sync', category: '', label: key, description: '', kind: 'string',
    default_value: 'simple', current_value: views[key], is_default: views[key] === 'simple' })

  return async (command, args) => {
    switch (command) {
      case 'get_local_did': return DID
      case 'list_skills': case 'list_subjects': case 'list_subject_fields': case 'list_skill_graph_edges':
      case 'list_skill_graph_relations': case 'get_skill': case 'list_credential_anchors':
        return atlas.invoke(command, args)
      case 'list_credentials':
        return structuredClone(args?.skillId ? creds.filter(vc => vc.credentialSubject.skillId === args.skillId) : creds)
      case 'list_derived_states': return structuredClone(derived)
      case 'recompute_all': return derived.length
      case 'resolve_display_names': return { [ACADEMY]: 'Northwind Academy' }
      case 'resolve_profiles': return {}
      case 'get_my_skill_graph': return { subject_did: DID, nodes: held.map(([id]) => ({
        id, name: skillsById.get(id)?.name ?? id, bloom_level: skillsById.get(id)?.bloom_level ?? 'apply',
        subject_name: skillsById.get(id)?.subject_name ?? null, public: true, teaching: id === 'skill_sorting',
      })), edges: [] }
      case 'get_talent_index_preview': return {
        candidates: held.map(([id, level, band]) => ({ skillId: id, name: skillsById.get(id)?.name ?? id, level: band, issuerClusters: 1, bloomLevel: level, consented: false })),
        consent: { skills: [], displayName: false, bio: false }, record: null,
      }
      case 'assessment_plan_goal': {
        const ids = (args?.goalSkillIds as string[] | undefined) ?? []
        // The CI/CD skill has an assessment; the others are learned in a course.
        return { steps: ids.map(id => ({ skill_id: id, name: skillsById.get(id)?.name ?? id, bloom_level: 'apply', status: 'available', is_goal: true,
          has_assessment: id === 'skill_ci_cd', assessable_now: id === 'skill_ci_cd', cooldown_until: null, blocked_reason: null })),
          assessable_count: 0, next_skill_id: null, goals_earned: 0, goals_total: ids.length }
      }
      case 'compute_learning_path': {
        const ids = (args?.goalSkillIds as string[] | undefined) ?? []
        let open = true
        const steps = (PATHS[ids[0] ?? ''] ?? []).map(id => {
          const status = earned.has(id) ? 'earned' : open ? ((open = false), 'available') : 'locked'
          return { skill_id: id, name: skillsById.get(id)?.name ?? id, bloom_level: skillsById.get(id)?.bloom_level ?? 'apply',
            subject_name: skillsById.get(id)?.subject_name ?? null, prerequisite_ids: [], status, is_goal: id === ids[0],
            course_recs: id === 'skill_python' ? [{ id: 'course-sorting', title: 'Sorting algorithms' }] : [] }
        })
        return { steps, total: steps.length, earned_count: steps.filter(step => step.status === 'earned').length, goal_skill_ids: ids }
      }
      case 'list_settings': {
        const settings = await base(command, args) as Array<{ key: string, current_value: string }>
        const targets = settings.find(entry => entry.key === 'learner.targets')
        if (targets) targets.current_value = JSON.stringify(empty ? [] : GOALS)
        return [...settings, ...Object.keys(views).map(viewEntry)]
      }
      case 'set_setting':
        if (typeof args?.key === 'string' && args.key in views) { views[args.key] = String(args.value); return null }
        break
      case 'list_courses': return ((await base(command, args)) as unknown[]).map(withCourseSkills)
      case 'get_course': return withCourseSkills(await base(command, args))
    }
    return base(command, args)
  }
}
