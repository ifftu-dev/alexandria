// The installed course player and bundled plugin talk across their real
// MessageChannel. Only this browser fixture supplies the native IPC answers.
import type { IrlAttempt } from '@/types'
import manifest from '../../plugins/builtin/irl-review/manifest.json'
import { createDefaultIrlReviewConfig } from '@/utils/irlReviewConfig'

export function learnerReviewBackend(fallback: (command: string, args?: Record<string, unknown>) => Promise<unknown>) {
  const config = { ...createDefaultIrlReviewConfig(), prompt: 'Upload your field notes.', accept: '.txt',
    rubric: [], completion_rule: 'released_passing' as const }
  const elementId = 'field-notes'
  const enrollmentId = 'enrollment-sorting'
  const installed = { plugin_id: manifest.id, plugin_cid: 'review-fixture', version: manifest.version, enabled: true }
  const history = (): IrlAttempt[] => JSON.parse(sessionStorage.getItem('learner-attempts') ?? '[]')
  const remember = (attempts: IrlAttempt[]) => sessionStorage.setItem('learner-attempts', JSON.stringify(attempts))
  return async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    switch (command) {
      case 'get_account_status': return { roles: ['learner'], activation_state: 'active' }
      case 'course_staff_list_my_courses': return []
      case 'list_elements': return [{ id: elementId, title: 'Field notes', chapter_id: 'chapter-sorting', element_type: 'plugin',
        plugin_id: manifest.id, plugin_min_version: manifest.version, content_inline: JSON.stringify(config), position: 0 }]
      case 'resume_lesson': return { chapter_id: 'chapter-sorting', element_id: elementId }
      case 'plugin_resolve': return installed
      case 'plugin_get_manifest': return manifest
      case 'plugin_list_permissions':
      case 'irl_list_my_submissions': return []
      case 'plugin:dialog|open': return ['/fixture/notes.txt']
      case 'plugin:fs|read_file': return Array.from(new TextEncoder().encode('Exactly three roots.'))
      case 'irl_attempt_history': return history()
      case 'irl_start_attempt': {
        const attempt: IrlAttempt = { id: 'attempt-1', number: 1, element_id: elementId, enrollment_id: enrollmentId, course_id: 'course-sorting',
          course_document_cid: null, course_document_version: null, course_version: 1, activity_version: 'field-notes-v1',
          plugin_cid: installed.plugin_cid, plugin_version: installed.version, config, started_at: new Date().toISOString(), submitted_at: null,
          review_state: null, replacement_requested_at: null, revision_of_attempt_id: null, outcomes: [], revisions: [] }
        remember([attempt])
        return attempt
      }
      case 'irl_save_evidence': {
        const attempt = history()[0]!
        const evidence = args?.evidence as { comment: string; skills: string[]; files: { name: string; mime: string; size: number }[] }
        attempt.submitted_at = new Date().toISOString()
        attempt.revisions.push({ ...evidence, number: Number(args?.revision), submitted_at: attempt.submitted_at,
          late: false, received_at: null, receipt: 'saved_local', evidence_hash: 'fixture' })
        remember([attempt])
        return { attempt, progress: { enrollment_id: enrollmentId, element_id: elementId, status: 'submitted' } }
      }
      case 'get_progress': return history().some(a => a.submitted_at) ? [{ enrollment_id: enrollmentId, element_id: elementId, status: 'submitted' }] : []
      default: return fallback(command, args)
    }
  }
}
