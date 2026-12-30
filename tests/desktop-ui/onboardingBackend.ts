// The IPC the onboarding and wallet-picker screens use beyond the fixture's
// basics: peers for the sky, wallet creation, the goal catalogue, skills and
// the `learner.targets` setting. `?peers=N` connects N peers; `?existing=many`
// lists three wallets, one of them a child's, and `?existing=crowd` lists twelve.
import type { GoalTemplate, SkillInfo, SkillSuggestion, SubjectInfo } from '@/types'

const params = new URLSearchParams(location.search)
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()

export const onboardingTemplates: GoalTemplate[] = [
  { id: 'gt_role_be', kind: 'job_role', key: 'backend_engineer', label: 'Backend Engineer', skill_ids: ['skill_rest_api', 'skill_sql', 'skill_docker', 'skill_ci_cd'], ratified: true },
  { id: 'gt_role_fe', kind: 'job_role', key: 'frontend_engineer', label: 'Frontend Engineer', skill_ids: ['skill_javascript', 'skill_typescript', 'skill_html_css', 'skill_vue'], ratified: true },
  { id: 'gt_role_ds', kind: 'job_role', key: 'data_scientist', label: 'Data Scientist', skill_ids: ['skill_python', 'skill_sql', 'skill_statistics'], ratified: true },
  { id: 'gt_exam_gate', kind: 'exam', key: 'gate_cse', label: 'GATE — Computer Science', skill_ids: ['skill_big_o', 'skill_arrays', 'skill_graphs', 'skill_dp', 'skill_logic'], ratified: true },
  { id: 'gt_exam_jee', kind: 'exam', key: 'jee_main', label: 'JEE Main (Engineering entrance)', skill_ids: ['skill_logic', 'skill_sets', 'skill_probability'], ratified: true },
  { id: 'gt_cur_cbse10', kind: 'curriculum', key: 'cbse.grade10', label: 'CBSE — Grade 10', board: 'CBSE', grade: '10', skill_ids: ['skill_logic', 'skill_sets', 'skill_probability'], ratified: true },
  { id: 'gt_cur_cbse12', kind: 'curriculum', key: 'cbse.grade12', label: 'CBSE — Grade 12', board: 'CBSE', grade: '12', skill_ids: ['skill_derivatives', 'skill_integrals', 'skill_probability', 'skill_logic'], ratified: true },
]

const subjects: SubjectInfo[] = [
  { id: 'sub_fractions', name: 'Fractions and decimals', description: null, subject_field_id: 'math', subject_field_name: 'Mathematics', skill_count: 3, created_at: null },
  { id: 'sub_coding', name: 'Coding for beginners', description: null, subject_field_id: 'cs', subject_field_name: 'Computer science', skill_count: 3, created_at: null },
]

const skill = (id: string, name: string, subject: string | null, dependents = 0, prerequisites = 0): SkillInfo => ({
  id, name, description: null, subject_id: subject, subject_name: null, subject_field_id: null, subject_field_name: null,
  bloom_level: 'apply', prerequisite_count: prerequisites, dependent_count: dependents, created_at: null,
})

const skills: SkillInfo[] = [
  skill('skill_python', 'Python', null, 9), skill('skill_sql', 'SQL', null, 8), skill('skill_git', 'Git', null, 7),
  skill('skill_rest_api', 'REST API Design', null, 3, 2), skill('skill_docker', 'Docker', null, 4, 1), skill('skill_ci_cd', 'CI/CD Pipelines', null, 2, 2),
  skill('skill_javascript', 'JavaScript', null, 6), skill('skill_typescript', 'TypeScript', null, 3, 1), skill('skill_vue', 'Vue.js', null, 1, 2),
  skill('skill_big_o', 'Big-O Analysis', null, 5, 1), skill('skill_arrays', 'Arrays', null, 6), skill('skill_graphs', 'Graphs', null, 2, 2),
  skill('skill_logic', 'Logic', null, 9), skill('skill_sets', 'Sets', null, 5), skill('skill_probability', 'Probability', null, 4, 1),
  skill('skill_fractions', 'Fractions', 'sub_fractions', 6), skill('skill_times_tables', 'Times tables', 'sub_fractions', 7), skill('skill_decimals', 'Decimals', 'sub_fractions', 4, 1),
  skill('skill_scratch', 'Scratch coding', 'sub_coding', 3), skill('skill_loops', 'Loops', 'sub_coding', 2, 1), skill('skill_reading', 'Reading stories', 'sub_coding', 5),
]

const resumeMatches: SkillSuggestion[] = [
  { skill_id: 'skill_ci_cd', name: 'CI/CD Pipelines', score: 0.9, matched: 'CI/CD pipelines' },
  { skill_id: 'skill_javascript', name: 'JavaScript', score: 0.8, matched: 'node.js' },
  { skill_id: 'skill_sql', name: 'SQL', score: 0.7, matched: 'postgres' },
  { skill_id: 'skill_typescript', name: 'TypeScript', score: 0.4, matched: 'TS' },
  { skill_id: 'skill_vue', name: 'Vue.js', score: 0.35, matched: 'vue' },
  { skill_id: 'skill_rest_api', name: 'REST API Design', score: 0.3, matched: 'REST' },
]

const wallet = (id: string, name: string, minutes: number, extra: Record<string, unknown> = {}) => ({
  id, username: name.toLowerCase().replace(/\W+/g, '_'), display_name: name, network_id: 'preprod', color: '#6366f1',
  avatar: { kind: 'folio', value: { seed: `ax-${id}` } }, unlock_mode: 'password', roles: ['learner'],
  management_mode: 'self_managed', local_child: false, is_active: false, has_biometric: false,
  created_at: ago(9000), last_unlocked_at: ago(minutes), ...extra,
})

let targets = '[]'
/** What the spec can read back: claimed skills and their document types, and the wallets made or restored. */
export const onboardingCalls: { command: string; args: Record<string, unknown> }[] = []

/** Answers an onboarding command, or returns `undefined` when it is not one. */
export function onboardingCommand(command: string, args: Record<string, unknown> = {}): { value: unknown } | undefined {
  // Other screens share the fixture's goal templates and empty settings.
  const onboarding = params.get('screen') === 'onboarding'
  if (!onboarding && ['list_settings', 'set_setting', 'list_goal_templates'].includes(command)) return undefined
  switch (command) {
    case 'p2p_peers': {
      const count = Number(params.get('peers') ?? 0)
      return { value: Array.from({ length: count }, (_, i) => `12D3KooWFixturePeer${String(i).padStart(3, '0')}`) }
    }
    case 'list_profiles':
      if (params.get('existing') === 'many') {
        return { value: [
          wallet('3f9a2c71be04d5e2', 'Asha Rao', 2),
          wallet('81c0d4e9a7f21b36', 'Dev Mehta', 60 * 26),
          wallet('c47e19a0d2b8f563', 'Mira', 60 * 24 * 3, { local_child: true, unlock_mode: 'age_appropriate_pin', avatar: { kind: 'emoji', value: '🦊' } }),
        ] }
      }
      if (params.get('existing') === 'crowd') {
        // Most recently opened first, as the backend sends them. Two share a name.
        const names = ['River', 'Juniper', 'Ash', 'Zoë', 'Fern', 'Cedar', 'Juniper', 'Sage', 'Clover', 'Pip', 'Robin', 'Indigo']
        return { value: names.map((name, i) => wallet(`3f9a2c71be04${(0xa1b0 + i).toString(16)}`, name, i * 60)) }
      }
      return undefined
    // `taken_name` belongs to somebody else; `offline_name` cannot be checked.
    case 'check_username_availability':
      onboardingCalls.push({ command, args })
      return { value: { available: args.username !== 'taken_name', authoritative: args.username !== 'offline_name' } }
    case 'create_profile':
      onboardingCalls.push({ command, args })
      return { value: {
        summary: wallet('new-wallet', String(args.displayName ?? 'New'), 0),
        mnemonic: 'orbit canyon velvet ladder ripple amber forest humble cotton nephew island quote tiger mango sail anchor bright fossil wisdom carpet lunar violet pepper zebra',
        wallet: { stake_address: 'stake_test', payment_address: 'addr_test' },
        profile: null,
      } }
    case 'restore_profile_with_mnemonic':
      onboardingCalls.push({ command, args })
      return { value: { wallet: { stake_address: 'stake_test', payment_address: 'addr_test' }, profile: null } }
    case 'get_active_profile_id': return onboarding ? { value: 'new-wallet' } : undefined
    case 'get_profile_session_token': return { value: 'fixture-session' }
    case 'get_profile_cleanup_required': return { value: false }
    case 'list_settings':
      return { value: [{
        key: 'learner.targets', scope: 'sync', category: 'learner', label: 'Goals', description: '',
        kind: 'json', default_value: '[]', current_value: targets, is_default: targets === '[]',
      }] }
    case 'set_setting':
      if (args.key === 'learner.targets') targets = String(args.value)
      return { value: null }
    case 'list_goal_templates': return { value: onboardingTemplates }
    case 'list_subjects': return { value: subjects }
    case 'list_skills':
      return { value: args.subjectId ? skills.filter((entry) => entry.subject_id === args.subjectId) : skills }
    case 'resolve_goal': {
      const input = args.input as { kind: string; key?: string; board?: string; grade?: string }
      const tpl = onboardingTemplates.find((entry) => entry.kind === input.kind && (entry.key === input.key || (entry.board === input.board && entry.grade === input.grade)))
      return { value: { label: tpl?.label ?? 'Goal', goal_skill_ids: tpl?.skill_ids ?? [], suggestions: [], resolution_provenance: 'template' } }
    }
    case 'plugin:dialog|open': return { value: '/Users/asha/Documents/Asha Rao resume.pdf' }
    case 'plugin:fs|stat': return { value: { size: 2048, isFile: true } }
    case 'plugin:fs|read_file': return { value: [37, 80, 68, 70] }
    case 'content_add': return { value: { hash: 'fixture-hash', size: 4 } }
    case 'bootstrap_extract_text': return { value: 'Professional summary. Work experience: built CI/CD pipelines with node.js and postgres.' }
    case 'bootstrap_extract': return { value: resumeMatches }
    case 'decision_learning_review': throw new Error('No AI provider')
    case 'bootstrap_confirm':
      onboardingCalls.push({ command, args })
      return { value: (args.skillIds as string[]).length }
    case 'emit_automation_event': return { value: null }
    default: return undefined
  }
}
