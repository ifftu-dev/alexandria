import type { ActivityGuide, DraftBrief, Chapter, Course, CourseMatches, DraftKind, Element, LessonMatch, Package, PackageDescription, StudioConnection, StudioDocument, StudioRun } from '@/types'
import pythonGuide from '../../plugins/builtin/editor-python/studio.json'
import reviewGuide from '../../plugins/builtin/irl-review/studio.json'
import sceneDraft from '../../crates/alexandria-studio/tests/fixtures/scene-draft.json'
import { writeWav } from '@/media-studio/sound'
import { cmi5Backend } from './cmi5Backend'
import cmi5Description from './package-player/cmi5/description.json'
import { packageBackend, packageDescriptionOf, type PackageFixtureName } from './packageBackend'

const IMAGE = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAAIHRFWHRDb21tZW50AFByaXZhdGUgZml4dHVyZSBtZXRhZGF0YenWRQgAAAAMSURBVHicY/jPwAAAAwEBAMn+ku8AAAAASUVORK5CYII='
const HASH = 'ab'.repeat(32)

/** File picker paths the fixture knows: one good package, one per refusal code. */
export const GOOD_PACKAGE = '/packages/workshop-safety.zip'
export const REFUSAL_CODES = [
  'not_an_archive', 'no_manifest', 'manifest_unparseable', 'unsupported_standard',
  'launch_resource_missing', 'launch_resource_remote', 'unsafe_entry_path', 'limit_exceeded',
] as const

/** What the first lesson shares with others: `?matches=` none, one, many or failed. */
function matchesOf(lesson: Element): CourseMatches {
  const kind = new URLSearchParams(location.search).get('matches')
  if (kind === 'failed') throw new Error('matches_unavailable')
  const shared = 'Breadth-first search visits every vertex one step away before any vertex two steps away. A queue keeps the order: the vertex that has waited longest is always the next to leave. '
  const match = (n: number): LessonMatch => {
    const ref = { course_id: `course-${n}`, course_title: n ? `Graph search ${n}` : 'Graph search', document: 'cd'.repeat(32), lesson_id: `lesson-${n}` }
    return {
      lesson_id: lesson.id, lesson_title: lesson.title, course_id: ref.course_id, course_title: ref.course_title,
      credit: { kind: 'course', title: 'Searching a graph, step by step', authors: 'Leo Fischer', licence: 'cc-by', use: 'quoted', ref },
      credited: (lesson.sources ?? []).some(source => source.ref?.course_id === ref.course_id),
      passages: [{ ours: { before: '', passage: shared, after: 'Mark each vertex as you add it, not as you remove it.' }, theirs: { before: 'Here is the idea in one line. ', passage: shared, after: '' } }],
      total: n ? 1 : 3, letters: 148 - n,
    }
  }
  const count = kind === 'one' ? 1 : kind === 'many' ? 5 : 0
  const matches = Array.from({ length: count }, (_, n) => match(n))
  return { compared: 412, updated_at: Math.floor(Date.now() / 1000) - 600, waiting: kind === 'many' ? 2 : 0,
    matches: [...matches.filter(m => !m.credited), ...matches.filter(m => m.credited)] }
}

/**
 * A fake host for the course editor: an instructor's draft course with a text
 * lesson and a package element over a player fixture package (the SCORM 1.2
 * player fixture unless `fixture` names another, or the cmi5 fixture with
 * `cmi5`). Importing answers from a table of file paths; a preview is served
 * by the player fixture's backend, so the preview really launches the
 * package. Studio drafts answer from a stub connection for summary, quiz,
 * hint_ladder and flashcards, or a malformed reply with `control.draftReply`.
 * Every command is recorded.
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
    version: 1, status: 'draft', published_at: null, on_chain_tx: null, created_at: '2026-11-01', updated_at: '2026-11-01', licence: 'cc-by',
  }
  const chapter: Chapter = { id: 'chapter-1', course_id: course.id, title: 'Before the floor', description: null, position: 0 }
  const elements: Element[] = [
    { id: 'element-text', chapter_id: chapter.id, title: 'House rules', element_type: 'text', content_cid: null,
      content_inline: new URLSearchParams(location.search).has('draftImages')
        ? `<figure><img src="${IMAGE}"><figcaption>Gear</figcaption></figure><figure><img src="${IMAGE}"><figcaption>Emergency stop button</figcaption></figure>` : 'Read this first.', position: 0, duration_seconds: null },
    { id: 'element-package', chapter_id: chapter.id, title: 'Workshop safety', element_type: 'package', content_cid: HASH,
      content_inline: null, position: 1, duration_seconds: null },
  ]
  if (new URLSearchParams(location.search).has('filmed')) {
    elements.push({ id: 'element-video', chapter_id: chapter.id, title: 'Watch the lockout', element_type: 'video', content_cid: HASH,
      content_inline: null, position: 2, duration_seconds: 95, captions: [] })
  }
  const imported = new Set<string>([HASH])
  const calls: { command: string, args: unknown }[] = []
  const control = { nextPath: GOOD_PACKAGE as string | null, refuseUpdate: false, draftReply: 'valid' as 'valid' | 'malformed' }
  const connection = (id: string, name: string, location: StudioConnection['location'], endpoint: string): StudioDocument<StudioConnection> =>
    ({ id, revision: 1, value: { id, name, endpoint, model: 'small', location, capability: 'text', supports_images: id === 'conn-hosted', enabled: true, has_key: location === 'cloud' } })
  const connections = [
    connection('conn-local', 'Llama on this laptop', 'local', 'http://127.0.0.1:11434/v1'),
    connection('conn-hosted', 'Hosted small model', 'cloud', 'https://api.example.com/v1'),
  ]
  // The guides the app ships, so the screens are tested on their real shapes.
  const guides: Record<string, { activities: (ActivityGuide & { example: { content: unknown, right?: unknown, wrong?: unknown } })[] }> = {
    'editor-python': pythonGuide as never, 'irl-review': reviewGuide as never,
  }
  const guideOf = (activity: string) => {
    const [plugin = '', id] = activity.split('/')
    return guides[plugin]!.activities.find(item => item.id === id)!
  }
  const written = (activity: string) => {
    const { content, right, wrong } = guideOf(activity).example
    return JSON.stringify({ title: 'Count the exits', content, right, wrong })
  }
  const storeBrief = (args: Record<string, unknown>, brief: DraftBrief) => {
    const lesson = elements.find(item => item.id === args.elementId)!
    const chosen = connections.find(item => item.id === args.connectionId)!
    const id = `draft-${lesson.id}-${brief.step === 'write' ? brief.activity : 'plan'}`
    const doc: StudioDocument<StudioRun> = { id, revision: 1, value: {
      id, course_id: course.id, element_id: lesson.id, workflow_name: '', workflow_revision: 0, target_fingerprint: 'f',
      original_content: lesson.content_inline, context: '{}', status: 'prepared',
      steps: [{ role: 'draft', connection: chosen.value, effective_prompt: '', output: null }],
      error: null, created_at: '2027-01-02T00:00:00Z', applied_fingerprint: null,
      draft: { kind: brief.step === 'write' ? 'activity' : 'activity_plan', reviewed: false, edited: false, brief },
    } }
    drafts.set(id, drafts.get(id) ?? doc)
    return structuredClone(drafts.get(id)!)
  }
  let sceneDrafts = 0
  const replyTo = (brief?: DraftBrief | null) => {
    if (brief?.step === 'write') return written(brief.activity)
    return brief?.step === 'scenes' && brief.scene ? JSON.stringify({ scenes: [sceneDraft.scenes[2]] }) : undefined
  }
  const REPLIES: Record<DraftKind, string> = {
    activity: '',
    video_scenes: JSON.stringify(sceneDraft),
    activity_plan: JSON.stringify({ suggestions: [
      { activity: 'editor-python/exercise', tests: 'Write a loop that counts the fire exits.', why: 'The lesson is about doing it, not naming it.' },
      { activity: 'irl-review/reviewed_work', tests: 'Draw an evacuation plan for your floor.', why: 'Only a person can judge the plan.' },
    ] }),
    image_description: JSON.stringify({ description: 'A red stop button.' }),
    summary: JSON.stringify({
      summary: 'House rules keep everyone safe on the floor.',
      key_terms: [{ term: 'PPE', definition: 'Protective equipment you wear.' }, { term: 'Lockout', definition: 'Isolating a machine before work.' }],
    }),
    quiz: JSON.stringify({
      questions: [
        {
          question: 'What must happen before servicing a machine?',
          options: ['Leave it idling', 'Isolate and lock it out', 'Ask a bystander to watch it'],
          correct_index: 1,
        },
        {
          question: 'What does PPE stand for?',
          options: ['Personal protective equipment', 'Planned plant entry', 'Power panel enclosure'],
          correct_index: 0,
        },
      ],
    }),
    hint_ladder: JSON.stringify({
      hints: [
        'Think about removing power before touching moving parts.',
        'There is a specific rule for isolating equipment before work.',
        'It involves isolating and locking out the machine.',
      ],
    }),
    flashcards: JSON.stringify({
      cards: [
        { front: 'PPE', back: 'Protective equipment worn to guard against hazards.' },
        { front: 'Lockout', back: 'Isolating a machine from energy before servicing it.' },
      ],
    }),
  }
  const drafts = new Map<string, StudioDocument<StudioRun>>()
  // A lesson video being made. A "voice" is a hum as long as its sentence.
  const voice = { offered: true, state: new URLSearchParams(location.search).has('voice') ? 'ready' : 'absent', size_bytes: 342_000_000, model: 'Kokoro 82M', speakers: [
    { id: 'af_heart', name: 'Heart', language: 'en', region: 'US' }, { id: 'hf_alpha', name: 'Alpha', language: 'hi', region: 'IN' },
  ] }
  let video: { element_id: string, revision: number, plan: { title: string, voice: string | null, scenes: { recording?: unknown }[] }, kept_element_id: string | null } | null = null
  const files = new Map<string, Uint8Array>()
  const hum = (text: string) => {
    const samples = new Float32Array(Math.round(24_000 * text.length / 40))
    samples.forEach((_, i) => { samples[i] = 0.2 * Math.sin(i / 20) })
    return writeWav({ samples, sampleRate: 24_000 }).buffer
  }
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
    calls.push({ command, args: command === 'package_launch_open' ? { hash: args.hash } : JSON.parse(JSON.stringify(args)) })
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
      case 'studio_list_lesson_images': return [{ index: 0, alt: '' }, { index: 1, alt: '' }]
      case 'studio_list_drafts': return [...drafts.values()].filter(item => item.value.course_id === args.courseId).map(item => structuredClone(item))
      case 'studio_prepare_draft': {
        const lesson = elements.find(item => item.id === args.elementId)
        const chosen = connections.find(item => item.id === args.connectionId)
        const kind = (args.kind as DraftKind | undefined) ?? 'summary'
        const item = typeof args.item === 'string' ? args.item : null
        if (!lesson || !chosen) throw new Error('permission_denied: course not found or not authored by you')
        const image = args.kind === 'image_description'
        const id = `draft-${lesson.id}-${kind}-${args.imageIndex ?? item ?? 'whole'}-${chosen.id}`
        const stored = drafts.get(id)
        if (stored) return structuredClone(stored)
        const doc: StudioDocument<StudioRun> = { id, revision: 1, value: {
          id, course_id: course.id, element_id: lesson.id, workflow_name: '', workflow_revision: 0, target_fingerprint: 'f',
          original_content: lesson.content_inline, context: image ? JSON.stringify({ image: IMAGE, nearby_text: args.imageIndex === 1 ? 'Emergency stop button' : 'Gear' }) : JSON.stringify({ lesson_title: lesson.title, lesson_text: lesson.content_inline }),
          status: 'prepared', steps: [{ role: 'draft', connection: chosen.value, effective_prompt: `Draft ${kind}.`, output: null }],
          error: null, created_at: '2026-12-06T00:00:00Z', applied_fingerprint: null,
          draft: { kind, reviewed: false, edited: false, ...(image ? { image_index: Number(args.imageIndex) } : {}), ...(item ? { item } : {}) },
        } }
        drafts.set(id, doc)
        return structuredClone(doc)
      }
      case 'studio_plan_assessment': return storeBrief(args, { step: 'plan', choices: [{ activity: 'editor-python/exercise', name: 'Write Python' }] })
      case 'studio_prepare_activity': {
        const activity = String(args.activity)
        return storeBrief(args, { step: 'write', activity, goal: String(args.goal), guide: guideOf(activity),
          plugin: { plugin_id: `did:key:fixture#${activity.split('/')[0]}`, min_version: '1.0.0' } })
      }
      case 'studio_prepare_scenes': {
        const lesson = elements.find(item => item.id === args.elementId)!
        const chosen = connections.find(item => item.id === args.connectionId)!
        const scene = args.scene === null ? undefined : String(args.scene)
        const id = `scenes-${++sceneDrafts}`
        const doc: StudioDocument<StudioRun> = { id, revision: 1, value: {
          id, course_id: course.id, element_id: lesson.id, workflow_name: '', workflow_revision: 0, target_fingerprint: 'f',
          original_content: lesson.content_inline, context: JSON.stringify({ lesson_title: lesson.title, lesson_text: lesson.content_inline, scene }),
          status: 'prepared', steps: [{ role: 'draft', connection: chosen.value, effective_prompt: '', output: null }],
          error: null, created_at: '2027-01-02T00:00:00Z', applied_fingerprint: null,
          draft: { kind: 'video_scenes', reviewed: false, edited: false, brief: { step: 'scenes', scene, request: id } },
        } }
        drafts.set(id, doc)
        return structuredClone(doc)
      }
      case 'studio_send_draft': return saveDraft(draft(args.runId), (run) => {
        const kind = run.draft?.kind ?? 'summary'
        if (control.draftReply === 'valid') {
          run.status = 'review'; run.error = null; run.steps[0]!.output = replyTo(run.draft?.brief) ?? REPLIES[kind]
        } else {
          run.status = 'failed'; run.steps[0]!.output = null
          run.error = kind === 'activity' ? 'activity_check: The right answer scored 50 out of 100. It must score 100.' : kind === 'video_scenes' ? 'activity_check: The draft does not fit: scene 1' : 'The reply did not match the draft format, so it was discarded. The lesson is unchanged.'
        }
      })
      case 'studio_keep_draft': return saveDraft(draft(args.runId), (run) => {
        const kind = run.draft?.kind ?? 'summary'
        const parsed = JSON.parse(String(args.text))
        const labels = (args.labels ?? {}) as { quiz_title?: string, flashcards_heading?: string, summary_heading?: string }
        const element = elements.find(item => item.id === run.element_id)
        let keptElementId: string | undefined
        if (kind === 'summary' && element) {
          element.content_inline = `${element.content_inline ?? ''}\n\n## ${labels.summary_heading ?? 'Summary'}`
        } else if (kind === 'flashcards' && element) {
          element.content_inline = `${element.content_inline ?? ''}\n\n<h2>${labels.flashcards_heading ?? 'Flashcards'}</h2>`
        } else if (kind === 'quiz' && element) {
          const questions = (parsed.questions as { question: string, options: string[], correct_index: number }[]).map((q, index) => ({
            id: `q${index + 1}`,
            question: q.question,
            options: q.options,
            correct_index: q.correct_index,
            points: 1,
            prompt: q.question,
            type: 'single_choice',
            correct_indices: [q.correct_index],
          }))
          const insertPos = element.position + 1
          for (const el of elements) {
            if (el.chapter_id === element.chapter_id && el.position >= insertPos) el.position += 1
          }
          keptElementId = `element-quiz-${elements.length + 1}`
          elements.push({
            id: keptElementId,
            chapter_id: element.chapter_id,
            title: labels.quiz_title?.trim() || `${element.title} quiz`,
            element_type: 'quiz',
            content_cid: null,
            content_inline: JSON.stringify({ questions }, null, 2),
            position: insertPos,
            duration_seconds: null,
          })
          elements.sort((a, b) => a.position - b.position)
        } else if (run.draft?.brief?.step === 'write' && element) {
          keptElementId = `element-activity-${elements.length + 1}`
          for (const el of elements) if (el.position > element.position) el.position += 1
          elements.push({ id: keptElementId, chapter_id: element.chapter_id, title: parsed.title, element_type: 'plugin', content_cid: null,
            content_inline: JSON.stringify(parsed.content), position: element.position + 1, duration_seconds: null,
            plugin_id: run.draft.brief.plugin.plugin_id, plugin_min_version: run.draft.brief.plugin.min_version, practice: true })
          elements.sort((a, b) => a.position - b.position)
        } else if (kind === 'hint_ladder' && element && element.content_inline && run.draft?.item) {
          const quiz = JSON.parse(element.content_inline) as { questions: { id: string, hints?: string[] }[] }
          const target = quiz.questions.find(q => q.id === run.draft?.item)
          if (target) target.hints = parsed.hints as string[]
          element.content_inline = JSON.stringify(quiz, null, 2)
        }
        run.status = 'applied'
        run.draft = {
          ...run.draft,
          kind,
          reviewed: true,
          edited: JSON.stringify(parsed) !== REPLIES[kind],
          ...(JSON.stringify(parsed) !== REPLIES[kind] && { reviewed_output: parsed }),
          ...(run.draft?.item ? { item: run.draft.item } : {}),
          ...(keptElementId ? { kept_element_id: keptElementId } : {}),
        }
      })
      case 'studio_discard_draft': drafts.delete(draft(args.runId).id); return null
      case 'studio_undo_run': return saveDraft(draft(args.runId), (run) => {
        if (run.draft?.kept_element_id) {
          const idx = elements.findIndex(item => item.id === run.draft?.kept_element_id)
          if (idx >= 0) elements.splice(idx, 1)
          run.draft.kept_element_id = null
        }
        run.status = 'undone'
      })
      case 'studio_voice_status': return structuredClone(voice)
      case 'studio_voice_install': voice.state = 'ready'; return 'installed'
      case 'studio_speak': return hum(String(args.text))
      case 'studio_video_load': return video && [video.element_id, video.kept_element_id].includes(String(args.elementId)) ? structuredClone(video) : null
      case 'studio_video_save':
        if (args.revision !== (video?.revision ?? 0)) throw new Error('conflict')
        video = { element_id: String(args.elementId), revision: (video?.revision ?? 0) + 1, plan: structuredClone(args.plan) as NonNullable<typeof video>['plan'], kept_element_id: video?.kept_element_id ?? null }
        return structuredClone(video)
      case 'studio_video_credit': return video?.plan.voice && video.plan.scenes.some(scene => !scene.recording) ? [{ part: 'voice', by: 'ai', model: voice.model }] : []
      case 'studio_file_add': {
        const hash = (files.size + 1).toString(16).padStart(64, '0')
        files.set(hash, args as unknown as Uint8Array)
        return { hash, size: files.get(hash)!.length }
      }
      case 'content_resolve_bytes': {
        const file = files.get(String(args.identifier))
        return file ? [...file] : player.invoke(command, args)
      }
      case 'studio_video_keep': {
        const kept = args.video as { element_id: string, video: string, seconds: number }
        if (!video) throw new Error('no plan')
        if (!video.kept_element_id) {
          const from = elements.find(item => item.id === kept.element_id)!
          for (const el of elements) if (el.position >= from.position) el.position += 1
          elements.push({ id: 'element-kept-video', chapter_id: from.chapter_id, title: video.plan.title, element_type: 'video', content_cid: kept.video,
            content_inline: null, position: from.position - 1, duration_seconds: kept.seconds, captions: [] })
          elements.sort((a, b) => a.position - b.position)
          video.kept_element_id = 'element-kept-video'
        }
        return video.kept_element_id
      }
      case 'get_course_completion_policy': return null
      case 'list_chapters': return args.courseId === course.id ? [chapter] : []
      case 'list_elements': return elements.filter(item => item.chapter_id === args.chapterId).map(item => ({ ...item }))
      case 'list_element_skill_tags':
      case 'list_skills':
      case 'list_subject_fields': return []
      case 'update_course': {
        const req = args.req as { title?: string, description?: string, thumbnail_svg?: string, licence?: Course['licence'] }
        if (req.title) course.title = req.title
        if (req.description !== undefined) course.description = req.description
        if (req.licence) course.licence = req.licence
        if (req.thumbnail_svg !== undefined) course.thumbnail_svg = req.thumbnail_svg || null
        return { ...course }
      }
      case 'course_matches': return matchesOf(elements[0]!)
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
        const req = args.req as { title?: string, content_hash?: string, content_inline?: string, sources?: Element['sources'] }
        if (req.sources) element.sources = req.sources
        if (req.title) element.title = req.title
        if (req.content_hash) element.content_cid = req.content_hash
        if (req.content_inline !== undefined) element.content_inline = req.content_inline
        return { ...element }
      }
      case 'set_video_captions': {
        const element = elements.find(item => item.id === args.elementId)!
        const file = args.file as string | null
        if (file !== null && !file.includes('-->')) throw new Error('invalid_input: No captions were found in this file. Choose a .vtt or .srt file')
        element.captions = [...(element.captions ?? []).filter(track => track.lang !== args.lang),
          ...(file === null ? [] : [{ lang: String(args.lang), cid: HASH }])].sort((a, b) => a.lang.localeCompare(b.lang))
        return element.captions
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
