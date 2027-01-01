import { motionBackend } from './motionBackend'
import type { SettingEntry } from '@/composables/useSettings'

// Keep OS-level UI out of the walkthrough. All course, attempt, staff and
// grading responses come from the profile associated with this webview.
export function reviewNativeBackend(dispatch: (name: string, args: unknown) => Promise<unknown>) {
  const shell = motionBackend({ workspaces: ['teach'] })
  const native = new Set([
    'get_account_status', 'get_profile', 'get_wallet_info', 'get_course', 'list_courses', 'list_chapters', 'list_elements', 'get_course_completion_policy',
    'studio_get_course', 'studio_save_course', 'studio_list_drafts', 'studio_list_lesson_feedback',
    'plugin_list', 'plugin_list_available', 'plugin_capability_summary', 'plugin_get_manifest', 'plugin_get_settings',
    'plugin_resolve', 'plugin_list_permissions', 'content_add', 'content_get_text', 'content_resolve_text',
    'update_element', 'publish_course', 'list_enrollments', 'enroll', 'course_required_plugins',
    'list_element_skill_tags', 'get_course_completion_status', 'update_progress', 'get_progress', 'resume_lesson', 'record_last_lesson',
    'instructor_inbox', 'instructor_overview',
  ])
  return async (name: string, args: Record<string, unknown> = {}) => {
    if (native.has(name) || name.startsWith('irl_') || name.startsWith('course_staff_')) return dispatch(name, args)
    if (name === 'tutoring_status') return null
    if (name === 'tutoring_list_sessions') return []
    if (name === 'plugin:dialog|open') return [`/samples/${sessionStorage.getItem('sample-name')}`]
    if (name === 'plugin:fs|read_file') return Array.from(atob(sessionStorage.getItem('sample-png')!), char => char.charCodeAt(0))
    if (name === 'list_settings') {
      const settings = await shell.invoke(name, args) as SettingEntry[]
      for (const entry of settings) {
        const saved = sessionStorage.getItem(`review-${entry.key}`)
        if (saved !== null) Object.assign(entry, { current_value: saved, is_default: false })
      }
      return settings
    }
    if (name === 'set_setting' && String(args.key).startsWith('workspace.')) sessionStorage.setItem(`review-${String(args.key)}`, String(args.value))
    // The bundle is installed before the walkthrough, so no native download dialog is needed.
    if (name === 'plugin_ensure_installed') return Boolean(await dispatch('plugin_resolve', args))
    return shell.invoke(name, args)
  }
}
