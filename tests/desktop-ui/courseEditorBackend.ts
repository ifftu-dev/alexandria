import type { Chapter, Course, Element, Package, PackageDescription, StudioConnection, StudioDocument, StudioRun } from '@/types'
import { cmi5Backend } from './cmi5Backend'
import cmi5Description from './package-player/cmi5/description.json'
import { packageBackend, packageDescriptionOf, type PackageFixtureName } from './packageBackend'

const HASH = 'ab'.repeat(32)

/** File picker paths the fixture knows: one good package, one per refusal code. */
export const GOOD_PACKAGE = '/packages/workshop-safety.zip'
export const REFUSAL_CODES = [
  'not_an_archive', 'no_manifest', 'manifest_unparseable', 'unsupported_standard',
  'launch_resource_missing', 'launch_resource_remote', 'unsafe_entry_path', 'limit_exceeded',
] as const

/**
 * A fake host for the course editor: an instructor's draft course with a text
 * lesson and a package element over a player fixture package (the SCORM 1.2
 * player fixture unless `fixture` names another, or the cmi5 fixture with
 * `cmi5`). Importing answers from a table of file paths; a preview is served
 * by the player fixture's backend, so the preview really launches the
 * package. Studio drafts answer from a stub connection: a valid summary of
 * the text lesson, or a malformed reply with `control.draftReply`. Every
 * command is recorded.
 */
export function courseEditorBackend(options: { fixture?: PackageFixtureName, cmi5?: boolean } = {}) {
  const fixture = options.fixture ?? 'package-player'
  const cmi5 = options.cmi5 ? cmi5Backend() : null
  const player = cmi5 ?? packageBackend({ fixture })
  const packageDescription: PackageDescription = cmi5
    ? cmi5Description as unknown as PackageDescription
    : packageDescriptionOf(fixture)
  const stored: Package = { hash: HASH, standard: packageDescription.standard, title: packageDescription.title, description: packageDescription,
    archive_bytes: 4096, location: 'draft', imported_at: '2026-11-01T00:00:00Z', last_opened_at: null }
  const course: Course = {
    id: 'course-induction', title: 'Workshop induction', kind: 'course', description: null, author_address: 'stake-instructor',
    author_name: 'Fixture instructor', content_cid: null, thumbnail_cid: null, thumbnail_svg: null, tags: [], skill_ids: [],
    version: 1, status: 'draft', published_at: null, on_chain_tx: null, created_at: '2026-11-01', updated_at: '2026-11-01',
  }
  const chapter: Chapter = { id: 'chapter-1', course_id: course.id, title: 'Before the floor', description: null, position: 0 }
  const elements: Element[] = [
    { id: 'element-text', chapter_id: chapter.id, title: 'House rules', element_type: 'text', content_cid: null,
      content_inline: 'Read this first.', position: 0, duration_seconds: null },
    { id: 'element-package', chapter_id: chapter.id, title: 'Workshop safety', element_type: 'package', content_cid: HASH,
      content_inline: null, position: 1, duration_seconds: null },
  ]
  const imported = new Set<string>([HASH])
  const calls: { command: string, args: unknown }[] = []
  const control = { nextPath: GOOD_PACKAGE as string | null, refuseUpdate: false, draftReply: 'valid' as 'valid' | 'malformed' }
  const connection = (id: string, name: string, location: StudioConnection['location'], endpoint: string): StudioDocument<StudioConnection> =>
    ({ id, revision: 1, value: { id, name, endpoint, model: 'small', location, capability: 'text', enabled: true, has_key: location === 'cloud' } })
  const connections = [
    connection('conn-local', 'Llama on this laptop', 'local', 'http://127.0.0.1:11434/v1'),
    connection('conn-hosted', 'Hosted small model', 'cloud', 'https://api.example.com/v1'),
  ]
  const SUMMARY = JSON.stringify({
    summary: 'House rules keep everyone safe on the floor.',
    key_terms: [{ term: 'PPE', definition: 'Protective equipment you wear.' }, { term: 'Lockout', definition: 'Isolating a machine before work.' }],
  })
  const drafts = new Map<string, StudioDocument<StudioRun>>()
  function draft(id: unknown): StudioDocument<StudioRun> {
    const found = drafts.get(String(id))
    if (!found) throw new Error('invalid_input: Run not found')
    return found
  }
  function saveDraft(doc: StudioDocument<StudioRun>, change: (run: StudioRun) => void): StudioDocument<StudioRun> {
    const next = structuredClone(doc)
    change(next.value)
    next.revision += 1
    drafts.set(next.id, next)
    return structuredClone(next)
  }

  function importPackage(path: unknown): Package {
    if (path === GOOD_PACKAGE) {
      imported.add(HASH)
      return structuredClone(stored)
    }
    const code = REFUSAL_CODES.find(item => path === `/packages/${item}.zip`)
    if (code) throw new Error(`${code}: what the importer found in ${String(path)}`)
    throw new Error(`package files: cannot read ${String(path)}`)
  }

  async function invoke(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
    calls.push({ command, args: command === 'package_launch_open' ? { hash: args.hash } : structuredClone(args) })
    if (cmi5 && command.startsWith('package_preview_')) return cmi5.invoke(command, args)
    switch (command) {
      case 'plugin:dialog|open': return control.nextPath
      case 'get_course': return args.courseId === course.id ? course : null
      case 'studio_get_course':
        return { id: `studio-${course.id}`, revision: 1, value: { audience: '', prerequisites: '', outcome: '', initial_prompt: '',
          sources: [], tutor: { enabled: false, guidance: 'socratic', initial_prompt: '' } } }
      case 'studio_list_lesson_feedback': return []
      case 'studio_list_connections': return structuredClone(connections)
      case 'studio_list_workflows': return []
      case 'studio_get_settings': return { id: 'default', revision: 0, value: { roles: [] } }
      case 'studio_list_drafts': return [...drafts.values()].filter(item => item.value.course_id === args.courseId).map(item => structuredClone(item))
      case 'studio_prepare_draft': {
        const lesson = elements.find(item => item.id === args.elementId)
        const chosen = connections.find(item => item.id === args.connectionId)
        if (!lesson || !chosen) throw new Error('permission_denied: course not found or not authored by you')
        const id = `draft-${lesson.id}-${chosen.id}`
        const stored = drafts.get(id)
        if (stored) return structuredClone(stored)
        const doc: StudioDocument<StudioRun> = { id, revision: 1, value: {
          id, course_id: course.id, element_id: lesson.id, workflow_name: '', workflow_revision: 0, target_fingerprint: 'f',
          original_content: lesson.content_inline, context: JSON.stringify({ lesson_title: lesson.title, lesson_text: lesson.content_inline }),
          status: 'prepared', steps: [{ role: 'draft', connection: chosen.value, effective_prompt: 'Draft a summary.', output: null }],
          error: null, created_at: '2026-12-06T00:00:00Z', applied_fingerprint: null, draft: { kind: 'summary', reviewed: false, edited: false },
        } }
        drafts.set(id, doc)
        return structuredClone(doc)
      }
      case 'studio_send_draft': return saveDraft(draft(args.runId), (run) => {
        if (control.draftReply === 'valid') {
          run.status = 'review'; run.error = null; run.steps[0]!.output = SUMMARY
        } else {
          run.status = 'failed'; run.steps[0]!.output = null
          run.error = 'The reply did not match the draft format, so it was discarded. The lesson is unchanged.'
        }
      })
      case 'studio_keep_draft': return saveDraft(draft(args.runId), (run) => {
        const lesson = elements.find(item => item.id === run.element_id)
        if (lesson) lesson.content_inline = `${lesson.content_inline ?? ''}\n\n## Summary`
        run.status = 'applied'
        run.draft = { kind: 'summary', reviewed: true, edited: JSON.stringify(JSON.parse(String(args.text))) !== SUMMARY }
      })
      case 'studio_discard_draft': drafts.delete(draft(args.runId).id); return null
      case 'studio_undo_run': return saveDraft(draft(args.runId), (run) => { run.status = 'undone' })
      case 'get_course_completion_policy': return null
      case 'list_chapters': return args.courseId === course.id ? [chapter] : []
      case 'list_elements': return elements.filter(item => item.chapter_id === args.chapterId).map(item => ({ ...item }))
      case 'list_element_skill_tags':
      case 'list_skills': return []
      case 'package_import': return importPackage(args.path)
      case 'package_get': return imported.has(String(args.hash)) ? structuredClone(stored) : null
      case 'create_element': {
        const req = args.req as { title: string, element_type: string, content_hash?: string | null }
        if (req.element_type === 'package' && req.content_hash && !imported.has(req.content_hash)) {
          throw new Error(`not_a_package: no imported package has the hash ${req.content_hash}`)
        }
        const element: Element = { id: `element-${elements.length + 1}`, chapter_id: String(args.chapterId), title: req.title,
          element_type: req.element_type, content_cid: req.content_hash ?? null, content_inline: null, position: elements.length,
          duration_seconds: null }
        elements.push(element)
        return { ...element }
      }
      case 'update_element': {
        if (control.refuseUpdate) {
          throw new Error('package_result_self_reported: a package element carries no grading configuration')
        }
        const element = elements.find(item => item.id === args.elementId)
        if (!element) throw new Error('element not found')
        const req = args.req as { title?: string, content_hash?: string }
        if (req.title) element.title = req.title
        if (req.content_hash) element.content_cid = req.content_hash
        return { ...element }
      }
      // A preview runs on the player fixture's attempt rules, through the
      // preview commands only. The cmi5 host answers them itself.
      case 'package_preview_open': return player.invoke('package_attempt_open', args)
      case 'package_preview_fresh': return player.invoke('package_attempt_fresh', args)
      case 'package_preview_initialise': return player.invoke('package_attempt_initialise', args)
      case 'package_preview_commit': return player.invoke('package_attempt_commit', args)
      case 'package_preview_activities': return player.invoke('package_attempt_activities', args)
      case 'package_preview_terminate': return player.invoke('package_attempt_terminate', args)
      case 'package_preview_sequencing': return player.invoke('package_attempt_sequencing', args)
      case 'package_preview_sequencing_save': return player.invoke('package_attempt_sequencing_save', args)
      default: return player.invoke(command, args)
    }
  }

  return {
    invoke,
    control,
    called: (command: string) => calls.filter(call => call.command === command),
    /** The cmi5 fixture's session endpoint, when the element holds it. */
    endpoint: cmi5?.endpoint,
  }
}
