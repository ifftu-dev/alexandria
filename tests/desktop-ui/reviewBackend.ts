// IPC fixture for shell interaction tests. The separate device acceptance suite
// exercises identity verification, transfer and storage.
import type { IrlReviewDraft } from '@/types'
import type { SettingEntry } from '@/composables/useSettings'
import { createDefaultIrlReviewConfig, createDefaultIrlRubricCriterion } from '@/utils/irlReviewConfig'
import { motionBackend } from './motionBackend'

export function reviewBackend(theme: 'light' | 'dark', actor: string) {
  const shell = motionBackend({ theme, workspace: actor === 'learner' ? 'learn' : 'teach' })
  const capabilities = { role: actor === 'ta' ? 'teaching_assistant' : 'owner', can_review: true,
    can_manage_staff: actor !== 'ta', can_release_grades: actor !== 'ta', can_edit_course: actor !== 'ta' }
  const membership = { course_id: 'botany', course_title: 'Botany', owner_did: 'author', capabilities }
  const config = createDefaultIrlReviewConfig()
  config.prompt = 'Identify the roots in your original photograph.'
  config.cutoff_at = '2000-01-01T01:00:00Z'
  config.rubric = ['Root structure', 'Scale'].map((title, i) => ({ ...createDefaultIrlRubricCriterion(i + 1), title }))
  const at = '2026-04-13T12:00:00Z'
  // The learner is known by name; screens never print their DID.
  const learner = 'did:fixture:learner-asha'
  let reviewer = sessionStorage.getItem('reviewer')
  const notes: { text: string; author_did: string }[] = []
  return async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    switch (command) {
      case 'instructor_overview': return []
      case 'get_local_did': return actor
      case 'tutoring_status': return null
      case 'get_account_status': return { roles: actor === 'ta' ? ['learner'] : ['learner', 'instructor'], activation_state: 'active' }
      case 'course_staff_list_my_courses': return [membership]
      case 'course_staff_get_list': return { payload: { entries: [{ staff_did: 'ta', role: 'teaching_assistant', can_release_grades: false }] } }
      case 'list_settings': {
        const settings = await shell.invoke(command, args) as SettingEntry[]
        for (const entry of settings) {
          const saved = sessionStorage.getItem(`review-${entry.key}`)
          if (saved !== null) Object.assign(entry, { current_value: saved, is_default: false })
        }
        return settings
      }
      case 'set_setting': if (String(args?.key).startsWith('workspace.')) sessionStorage.setItem(`review-${String(args?.key)}`, String(args?.value)); break
      case 'instructor_inbox': return [{ kind: 'irl_submission', id: 'one', target_id: 'one', review_course_id: 'botany',
        title: 'Root photograph', subtitle: 'IRL Review', reviewer_did: reviewer, created_at: at }]
      case 'irl_staff_review': {
        const action = args?.action as { kind: string; draft: IrlReviewDraft; reviewer_did: string; text: string }
        if (action.kind === 'claim' && !reviewer) reviewer = actor
        if (action.kind === 'assign') reviewer = action.reviewer_did
        if (reviewer) sessionStorage.setItem('reviewer', reviewer)
        if (actor === 'ta' && reviewer !== actor) throw Error('Claim required')
        if (action.kind === 'note') notes.push({ text: action.text, author_did: actor })
        if (action.kind === 'save_draft') sessionStorage.setItem('review-draft', JSON.stringify(action.draft))
        return { actor_did: actor, learner_did: learner, reviewer_did: reviewer, capabilities, decision_version: 1, conflicted: false,
          notes, decisions: [], conflict_ids: [], draft: JSON.parse(sessionStorage.getItem('review-draft') ?? 'null'),
          attempt: { config, review_state: 'claimed', plugin_version: '1.2', revisions: [{ number: 1, comment: 'The roots before watering.',
            submitted_at: at, received_at: at, files: [{ name: 'roots.png', size: 68, mime: 'image/png' }] }] } }
      }
      case 'plugin_resolve': return null
      case 'irl_get_submission': return { id: 'custom', course_id: 'botany', status: 'pending', plugin_id: 'missing', plugin_version: '2.0.0',
        frozen_prompt: 'Play the recorded cadence.', skills_json: JSON.stringify(['skill-steady-tempo']), submission_json: JSON.stringify({ opaque: 'private-opaque-state', files: [{ name: 'cadence.wav', mime: 'audio/wav', size: 1092 }] }),
        learner_did: learner, reviewer_did: 'author', created_at: at }
      case 'resolve_display_names': return Object.fromEntries(((args?.dids as string[]) ?? []).filter(did => did === learner).map(did => [did, 'Asha Rao']))
      case 'resolve_profiles': return Object.fromEntries(((args?.dids as string[]) ?? []).filter(did => did === learner).map(did => [did, { username: 'asha', display_name: 'Asha Rao' }]))
      case 'get_skill': return args?.skillId === 'skill-steady-tempo'
        ? { skill: { id: 'skill-steady-tempo', name: 'Keep a steady tempo' }, prerequisites: [], dependents: [], related: [] }
        : null
      case 'course_staff_my_capabilities': return capabilities
      case 'irl_reassign_submission': if (args?.reviewerDid !== 'ta') throw Error('Expected a named course assistant'); return null
      case 'irl_review_attachment': return 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jS1sAAAAASUVORK5CYII='
      case 'irl_review_decide': {
        const request = args?.request as { decision: { kind: string; new_due_at?: string; reason?: string; score?: number }; draft: IrlReviewDraft }
        if (request.decision.kind === 'release' && !capabilities.can_release_grades) throw Error('Release delegation required')
        if (request.decision.kind === 'revision' && (!request.draft.feedback || !request.decision.new_due_at)) throw Error('Missing revision terms')
        if (request.decision.kind === 'escalate' && !request.decision.reason) throw Error('Missing escalation reason')
        return { conflicted: false, delivery: actor === 'ta' ? 'queued' : 'saved' }
      }
    }
    return shell.invoke(command, args)
  }
}
