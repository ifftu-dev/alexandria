import type {
  AppNotification, Chapter, ChatMessage, CourseTiming, ChatPreparedMessage, ChatThread, Classroom, ClassroomChannel, ClassroomMember, ClassroomMessage, Course, DiscussionItem, Element, Enrollment,
  Goal, GoalTemplate, GuardianLinkInfo, GuardianWardRequest, Identity, InterviewBundle, LessonSource, MadeWith, SkillInfo, StudioConnection, StudioDocument, TutoringSessionInfo,
  PersonRef, TutoringSessionStatus,
  JoinRequest,
} from '@/types'
import { familyPlannerFixture } from './familyPlannerFixture'
import { LEARNING_PERSONALIZATION_DEFINITIONS } from '@/composables/learningPersonalizationRegistry'
import type { SettingEntry } from '@/composables/useSettings'

/**
 * An unlocked learner (who also teaches, so the mode switcher shows) with two
 * goals, a small catalog and one enrolled course of three readings: enough for
 * the motion surfaces to render real data. The chat thread already holds
 * more history than its panel shows, and answers each question at once.
 * Each reading runs several screens on a phone and links its skill. An
 * unlisted course, `course-mixed`, holds a quiz and a plugin lesson.
 * Unknown commands are recorded, then
 * answered with an empty list (`list_*`, `*_list`) or null.
 * `inCall: false` leaves this device out of the live tutoring call.
 * `motion` stores a `ui.motion` preference on the device.
 * `chatEntry` and `homeLayout` store those display choices; `started`
 * finishes the first reading so the enrolled course shows progress; `covers`
 * gives courses their cover artwork by id (and adds two more catalog items).
 * `resume` (with `covers`) enrols in several courses for the Continue learning
 * carousel: three started, one finished, one never opened and an older
 * duplicate enrolment. `resumeCount` keeps only that many of the most recent
 * started courses, or adds older started ones after them.
 */
export function motionBackend({ tour = false, tourSeen = [], guardian = false, inCall = true, theme = 'light', locale = 'en', instructor = false, roles = guardian ? ['learner', 'instructor', 'parent'] : ['learner', 'instructor'], workspace = guardian ? 'family' : instructor ? 'teach' : 'learn', workspaces = workspace === 'learn' ? [] : [workspace], callKind = 'tutoring', motion, developerBuild = false, publishedTestData = false, previewPack = null, persistSettingsKey = null, chatEntry, homeLayout, started = false, homeHistory = false, teachingSeeds = false, covers = null, resume = false, resumeCount = null }: {
  chatEntry?: string
  homeLayout?: string
  started?: boolean
  homeHistory?: boolean
  teachingSeeds?: boolean
  resume?: boolean
  resumeCount?: number | null
  covers?: Record<string, string> | null
  developerBuild?: boolean
  /** A published test-network alpha: test data, but no other developer tools. */
  publishedTestData?: boolean
  previewPack?: string | null
  callKind?: TutoringSessionInfo['kind']
  inCall?: boolean
  theme?: 'light' | 'dark'
  locale?: string
  instructor?: boolean
  motion?: 'system' | 'reduced' | 'off'
  tour?: boolean
  /** First-run guides already seen (`ui.tour_seen`), e.g. `['learner']`. */
  tourSeen?: string[]
  /** The account's roles, whatever workspaces are added. */
  roles?: string[]
  /** The open workspace. */
  workspace?: string
  /** Workspaces added on this device. Defaults to the one that is open. */
  workspaces?: string[]
  /** A parent account in Family, with one linked child. */
  guardian?: boolean
  persistSettingsKey?: string | null
} = {}) {
  // Teaching teams: one co-instructor on the sorting course, three on graph search.
  const coInstructors: Record<string, PersonRef[]> = {
    'course-sorting': [{ did: 'did:fixture:tom', display_name: 'Tom Lee', username: 'tom' }],
    'course-graphs': [
      { did: 'did:fixture:tom', display_name: 'Tom Lee', username: 'tom' },
      { did: 'did:fixture:kim', display_name: null, username: 'kim' },
      { did: 'did:fixture:unnamed', display_name: null, username: null },
    ],
  }
  const course = (id: string, title: string, kind: 'course' | 'tutorial'): Course => ({
    id, title, kind, description: 'Fixture learning content', author_address: 'stake-instructor', author_name: 'Fixture instructor',
    creator_did: 'did:fixture:instructor', author_username: 'fixture_instructor', co_instructors: coInstructors[id] ?? [],
    content_cid: null, thumbnail_cid: null, thumbnail_svg: null, tags: null, skill_ids: ['skill-sorting'],
    version: 1, status: 'published', published_at: '2026-11-01', on_chain_tx: null, created_at: '2026-11-01', updated_at: '2026-11-01',
  })
  const courses = [
    course('course-sorting', 'Sorting algorithms', 'course'),
    course('course-graphs', 'Graph search', 'course'),
    course('tutorial-recursion', 'Recursion in ten minutes', 'tutorial'),
    ...covers ? [course('course-discrete', 'Discrete mathematics', 'course'), course('tutorial-big-o', 'Big-O in eight minutes', 'tutorial')] : [],
  ]
  // Someone else's openly licensed course, reachable by its address only.
  const open: Course = { ...course('course-open', 'Graph search for everyone', 'course'), author_address: 'stake-leo', author_name: 'Leo Fischer',
    author_username: null, creator_did: 'did:fixture:leo', content_cid: 'cd'.repeat(32), licence: 'cc-by' }
  if (teachingSeeds) {
    const me = { did: 'did:fixture:motion', display_name: 'Fixture instructor', username: null }
    const amara = { did: 'did:example:alexandria-dev-seed-amara', display_name: 'Amara Okafor', username: 'amara_okafor' }
    const ravi = { did: 'did:example:alexandria-dev-seed-ravi', display_name: null, username: 'ravi_k' }
    Object.assign(courses[0]!, { status: 'draft', creator_did: me.did, co_instructors: [amara] })
    Object.assign(courses[2]!, {
      status: 'draft', creator_did: null, author_address: 'dev-seed-person-ravi',
      author_name: ravi.display_name, author_username: ravi.username, provenance: 'ai_generated',
      co_instructors: [me],
    })
  }
  if (covers) for (const item of courses) item.thumbnail_svg = covers[item.id] ?? null
  const enrollments: Enrollment[] = [{ id: 'enrollment-sorting', course_id: 'course-sorting', course_document_cid: null, course_document_version: null,
    completion_policy_json: null, enrolled_at: '2026-11-01', completed_at: null, status: 'active', updated_at: '2026-11-01',
    last_element_id: started ? 'reading-2' : null }]
  const chapters: Chapter[] = [{ id: 'chapter-sorting', course_id: 'course-sorting', title: 'Comparison sorts', description: null, position: 0 }]
  const paragraph = (title: string, n: number) => `<p>${title}, step ${n}: compare two neighbouring items, swap them when they are out of order, and move one place along. Each pass leaves one more item where it belongs, so the unsorted part of the list shrinks from the end.</p>`
  const elements: Element[] = ['Bubble sort', 'Insertion sort', 'Merge sort'].map((title, position) => ({
    id: `reading-${position + 1}`, chapter_id: 'chapter-sorting', title, element_type: 'text',
    content_inline: `<p>${title} compares neighbouring items and moves the larger one along.</p>`
      + '<pre><code>compare(left, right)</code></pre>'
      + Array.from({ length: 14 }, (_, n) => paragraph(title, n + 1)).join('')
      + '<p>Read more in <a href="https://example.org/further-reading">further reading</a>.</p>',
    content_cid: null, position, duration_seconds: null,
  }))
  chapters.push({ id: 'chapter-open', course_id: open.id, title: 'Traversal', description: null, position: 0 })
  const maze: LessonSource = { kind: 'paper', title: 'The shortest path through a maze', authors: 'E. F. Moore', year: 1959, url: 'https://example.org/maze', use: 'quoted' }
  const aiHelp: MadeWith[] = [{ part: 'lesson', by: 'ai_edited', model: 'open-model-8b' }, { part: 'quiz', by: 'ai', model: 'open-model-8b' }]
  elements.push(...([['Breadth-first search', [maze]], ['Depth-first search', [maze]], ['The city map', [{ kind: 'other', title: 'City map', use: 'permission' }]]] as [string, LessonSource[]][])
    .map(([title, sources], position) => ({ id: `open-${position + 1}`, chapter_id: 'chapter-open', title, element_type: 'text', made_with: position ? [] : aiHelp, content_inline: `<p>${title}.</p>`,
      content_cid: 'ef'.repeat(32), position, duration_seconds: null, sources })))
  // Additional completed lessons for the Home weekly comparison fixture.
  const history = new Map<string, string>()
  if (homeHistory) {
    const now = new Date()
    const monday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - ((now.getDay() + 6) % 7))
    const earlier = (days: number) => new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() - days, 12).toISOString()
    history.set('reading-1', earlier(6))
    enrollments.push({
      ...enrollments[0]!, id: 'enrollment-graphs', course_id: 'course-graphs',
      status: 'completed', completed_at: earlier(1), updated_at: earlier(14), last_element_id: null,
    })
    chapters.push({ id: 'chapter-history', course_id: 'course-graphs', title: 'Graph search', description: null, position: 0 })
    const lessons = [
      [14, 1800], [13, 1440], [11, 60], [10, 1200], [8, 2160],
      [7, 2700], [6, 1200], [4, 3600], [3, 900], [1, 1800],
    ] as const
    for (const [position, [days, duration_seconds]] of lessons.entries()) {
      const id = `history-${position}`
      elements.push({ id, chapter_id: 'chapter-history', title: 'Graph search lesson',
        element_type: 'text', content_inline: null, content_cid: null, position, duration_seconds })
      history.set(id, earlier(days))
    }
  }
  const tex = new URLSearchParams(location.search).has('tex')
  if (tex) elements[0]!.content_inline = TEX_LESSON
  // One text lesson comes from the content store and lays out after entry.
  const fetchedReading = elements[1]!.content_inline
  elements[1]!.content_inline = null
  elements[1]!.content_cid = 'fixture-insertion-sort'
  const readingPositions = new Map<string, number>()
  const completedReadings = new Set<string>(started ? ['reading-1'] : [])
  chapters.push({ id: 'chapter-mixed', course_id: 'course-mixed', title: 'Practice', description: null, position: 0 })
  const quiz = { title: 'Check', pass_threshold: 0.5, questions: Array.from({ length: 3 }, (_, n) => ({
    id: `q${n + 1}`, type: 'single_choice', prompt: tex ? String.raw`How much work is $T(n) = \frac{n(n-1)}{2}$?` : `Which pass places item ${n + 1}?`,
    options: tex ? ['$O(n)$', '$O(n^2)$', String.raw`$O(n \log_2 n)$`] : ['The first', 'The last', 'Any'], correct_indices: [1], points: 1, difficulty: 1,
  })) }
  elements.push(
    { id: 'quiz-mixed', chapter_id: 'chapter-mixed', title: 'Sorting check', element_type: 'quiz',
      content_inline: JSON.stringify(quiz), content_cid: null, position: 0, duration_seconds: null },
    { id: 'plugin-mixed', chapter_id: 'chapter-mixed', title: 'Sort it yourself', element_type: 'plugin',
      content_inline: null, content_cid: null, position: 1, duration_seconds: null },
  )
  chapters.push({ id: 'chapter-recursion', course_id: 'tutorial-recursion', title: 'Recursion', description: null, position: 0 })
  elements.push({ id: 'video-recursion', chapter_id: 'chapter-recursion', title: 'The base case', element_type: 'video',
    content_inline: null, content_cid: null, position: 0, duration_seconds: 492 })
  if (covers) {
    chapters.push(
      { id: 'chapter-discrete', course_id: 'course-discrete', title: 'Logic', description: null, position: 0 },
      { id: 'chapter-big-o', course_id: 'tutorial-big-o', title: 'Big-O', description: null, position: 0 },
    )
    elements.push(
      { id: 'video-discrete', chapter_id: 'chapter-discrete', title: 'Propositions', element_type: 'video',
        content_inline: null, content_cid: null, position: 0, duration_seconds: 5400 },
      { id: 'video-big-o', chapter_id: 'chapter-big-o', title: 'Growth rates', element_type: 'video',
        content_inline: null, content_cid: null, position: 0, duration_seconds: 480 },
    )
  }
  if (resume && covers) {
    const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
    const enrol = (course_id: string, extra: Partial<Enrollment>): Enrollment => ({
      ...enrollments[0]!, id: `enrollment-${course_id}`, course_id, last_element_id: null, last_activity_at: null, ...extra,
    })
    chapters.push({ id: 'chapter-graphs', course_id: 'course-graphs', title: 'Traversal', description: null, position: 0 })
    elements.push(
      { id: 'graphs-bfs', chapter_id: 'chapter-graphs', title: 'Breadth-first search', element_type: 'text',
        content_inline: '<p>Visit neighbours level by level.</p>', content_cid: null, position: 0, duration_seconds: 600 },
      { id: 'graphs-dfs', chapter_id: 'chapter-graphs', title: 'Depth-first search', element_type: 'text',
        content_inline: '<p>Follow one path before backtracking.</p>', content_cid: null, position: 1, duration_seconds: 600 },
    )
    completedReadings.add('graphs-bfs')
    Object.assign(enrollments[0]!, { last_element_id: 'reading-2', last_activity_at: ago(180) })
    enrollments.unshift(enrol('course-graphs', { last_element_id: 'graphs-dfs', last_activity_at: ago(12), enrolled_at: '2026-10-01' }))
    enrollments.push(
      enrol('tutorial-recursion', { last_element_id: 'video-recursion', last_activity_at: ago(60 * 24 * 3), enrolled_at: '2026-12-01' }),
      enrol('course-discrete', { status: 'completed', completed_at: '2026-11-20', last_activity_at: ago(30) }),
      enrol('tutorial-big-o', { enrolled_at: '2026-12-20' }),
      { ...enrol('course-graphs', { last_element_id: 'graphs-bfs', last_activity_at: ago(60 * 24 * 30) }), id: 'enrollment-graphs-old', status: 'dropped' },
    )
    if (resumeCount !== null) {
      for (const id of ['course-graphs', 'course-sorting', 'tutorial-recursion'].slice(resumeCount)) {
        enrollments.splice(enrollments.findIndex(row => row.course_id === id && row.status === 'active'), 1)
      }
      const titles = ['Hash tables', 'Dynamic programming', 'Greedy choices', 'Binary trees', 'Heaps and queues']
      for (let n = 3; n < resumeCount; n++) {
        const id = `course-extra-${n}`
        courses.push(course(id, titles[(n - 3) % titles.length]!, 'course'))
        chapters.push({ id: `chapter-${id}`, course_id: id, title: 'Basics', description: null, position: 0 })
        elements.push({ id: `${id}-lesson`, chapter_id: `chapter-${id}`, title: `Lesson ${n + 1}`, element_type: 'text',
          content_inline: '<p>Fixture lesson.</p>', content_cid: null, position: 0, duration_seconds: 600 })
        enrollments.push(enrol(id, { last_element_id: `${id}-lesson`, last_activity_at: ago(60 * 24 * (n + 1)), enrolled_at: '2026-12-02' }))
      }
    }
  }
  // Lengths as `list_course_timings` reports them: a recorded duration, else
  // the per-type allowance (a short reading counts its minimum, one minute).
  const allowance: Record<string, number> = { text: 8, video: 12, quiz: 10, plugin: 8 }
  const lengthOf = (item: Element) => item.duration_seconds && item.duration_seconds > 0
    ? item.duration_seconds : (allowance[item.element_type] ?? 8) * 60
  const courseTimings = (): CourseTiming[] => [...courses, course('course-mixed', 'Sorting practice', 'course')].map((item) => {
    const lessons = chapters.filter(chapter => chapter.course_id === item.id)
      .flatMap(chapter => elements.filter(element => element.chapter_id === chapter.id))
    const total = lessons.reduce((sum, lesson) => sum + lengthOf(lesson), 0)
    const enrolment = enrollments.find(row => row.course_id === item.id)
    const done = lessons.filter(lesson => completedReadings.has(lesson.id))
    const doneSeconds = done.reduce((sum, lesson) => sum + lengthOf(lesson), 0)
    // Resume opens the last lesson opened, else the first one not finished.
    const next = lessons.find(lesson => lesson.id === enrolment?.last_element_id)
      ?? lessons.find(lesson => !completedReadings.has(lesson.id)) ?? null
    const raw = total > 0 ? Math.floor((doneSeconds * 100) / total) : null
    const percent = raw === null ? null : doneSeconds > 0 && doneSeconds < total ? Math.min(99, Math.max(1, raw)) : raw
    return {
      course_id: item.id, total_seconds: total, element_count: lessons.length,
      estimated: lessons.some(lesson => !(lesson.duration_seconds && lesson.duration_seconds > 0)),
      progress: enrolment ? {
        enrollment_id: enrolment.id, started: done.length > 0 || Boolean(enrolment.last_element_id), completed: Boolean(enrolment.completed_at),
        completed_seconds: doneSeconds, remaining_seconds: total - doneSeconds, percent,
        next_element_id: next?.id ?? null, next_element_title: next?.title ?? null, next_element_seconds: next ? lengthOf(next) : null,
      } : null,
    }
  })
  const skills: SkillInfo[] = ['Sorting', 'Searching', 'Recursion'].map(name => ({
    id: `skill-${name.toLowerCase()}`, name, description: null, subject_id: null, subject_name: 'Computer Science',
    subject_field_id: null, subject_field_name: null, bloom_level: 'apply', prerequisite_count: 0, dependent_count: 0, created_at: null,
  }))
  const templates: GoalTemplate[] = [{ id: 'template-data-engineer', kind: 'job_role', key: 'data-engineer', label: 'Data engineer', skill_ids: ['skill-searching'], ratified: true }]
  const goals: Goal[] = [
    { id: 'goal-algorithms', label: 'Algorithms foundations', goal_skill_ids: ['skill-sorting'], created_at: '2026-11-01' },
    { id: 'goal-recursion', label: 'Recursive thinking', goal_skill_ids: ['skill-recursion'], created_at: '2026-11-02' },
  ]
  const entry = (key: string, scope: SettingEntry['scope'], kind: SettingEntry['kind'], value: string): SettingEntry => ({
    key, scope, category: '', label: key, description: '', kind, default_value: value, current_value: value, is_default: true,
  })
  const settings: SettingEntry[] = [
    ...(tour ? [{ ...entry('ui.tour_seen', 'device', 'json', '[]'), current_value: JSON.stringify(tourSeen), is_default: tourSeen.length === 0 }] : []),
    ...(previewPack ? [entry('ui.search_pack_offer_seen', 'device', 'bool', 'false')] : []),
    ...(developerBuild ? [entry('dev.local_decisions_only', 'device', 'bool', 'false')] : []),
    entry('chat.auto_titles', 'sync', 'bool', 'true'),
    entry('learner.targets', 'sync', 'json', JSON.stringify(goals)),
    entry('tutoring.planned_sessions', 'device', 'json', '[]'),
    // Every install starts with Learn alone; the others are added, as they are on a device.
    { ...entry('workspace.added', 'device', 'json', '[]'), current_value: JSON.stringify(workspaces), is_default: !workspaces.length },
    { ...entry('workspace.current', 'device', 'string', 'learn'), current_value: workspace, is_default: workspace === 'learn' },
    entry('workspace.offers_declined', 'device', 'json', '[]'),
    entry('workspace.accents', 'sync', 'json', '{}'),
    entry('ui.theme', 'sync', 'string', theme),
    entry('ui.sidebar_collapsed', 'sync', 'bool', 'false'),
    entry('user.language', 'sync', 'string', locale),
    entry('ui.sidebar_sections', 'sync', 'json', '{}'),
    entry('guardian.start_screen', 'sync', 'string', 'notebooks'),
    entry('guardian.high_contrast', 'device', 'bool', 'false'),
    entry('notifications.enabled', 'sync', 'bool', 'true'),
    entry('ui.haptics', 'device', 'bool', 'true'),
    entry('ui.accent', 'sync', 'string', 'indigo'),
    entry('ui.density', 'sync', 'string', 'comfortable'),
    entry('ui.dark_depth', 'device', 'string', 'pitch'),
    entry('ui.font_scale', 'sync', 'string', 'md'),
    entry('ui.high_contrast', 'device', 'bool', 'false'),
    entry('ui.reduce_transparency', 'device', 'bool', 'false'),
    entry('settings.favorites', 'sync', 'json', '[]'),
    entry('settings.view_tier', 'device', 'string', 'essentials'),
    entry('nav.mobile_tabs', 'device', 'json', '{}'),
    entry('nav.desktop_layout', 'device', 'json', '{}'),
    entry('nav.topbar_pinned', 'device', 'json', '{}'),
    entry('nav.start_pages_mobile', 'sync', 'json', '{}'),
    entry('nav.start_pages_desktop', 'sync', 'json', '{}'),
    entry('dashboard.widget_config', 'sync', 'json', '{}'),
    entry('dashboard.widget_config_desktop', 'sync', 'json', '{}'),
    entry('dashboard.widget_config_mobile', 'sync', 'json', '{}'),
    entry('home.section_order_desktop', 'sync', 'json', '[]'),
    entry('home.section_order_mobile', 'sync', 'json', '[]'),
    { ...entry('ui.chat_entry', 'sync', 'string', 'tab'), current_value: chatEntry ?? 'tab', is_default: (chatEntry ?? 'tab') === 'tab' },
    { ...entry('ui.home_card_layout', 'sync', 'string', 'row'), current_value: homeLayout ?? 'row', is_default: (homeLayout ?? 'row') === 'row' },
    entry('ui.home_card_layout_desktop', 'sync', 'string', 'row'),
    entry('ui.home_card_layout_mobile', 'sync', 'string', 'row'),
    entry('ui.cover_progress_color', 'sync', 'string', 'gold'),
    ...motion ? [entry('ui.motion', 'device', 'string', motion)] : [],
    entry('input.keyboard_shortcuts', 'sync', 'json', '{}'),
    entry('input.touch_gestures_enabled', 'device', 'bool', 'false'),
    entry('input.touch_gesture_bindings', 'device', 'json', '{}'),
    ...LEARNING_PERSONALIZATION_DEFINITIONS.map(({ key, scope, kind, defaultValue }) =>
      entry(key, scope, kind, kind === 'json' ? JSON.stringify(defaultValue) : String(defaultValue)),
    ),
  ]
  if (persistSettingsKey && typeof sessionStorage !== 'undefined') {
    try {
      const saved = JSON.parse(sessionStorage.getItem(persistSettingsKey) ?? '{}') as Record<string, string>
      for (const item of settings) {
        if (Object.prototype.hasOwnProperty.call(saved, item.key)) {
          item.current_value = String(saved[item.key])
          item.is_default = item.current_value === item.default_value
        }
      }
    } catch {
      // Ignore corrupt test storage
    }
  }
  const persistSettings = () => {
    if (!persistSettingsKey || typeof sessionStorage === 'undefined') return
    const overrides: Record<string, string> = {}
    for (const item of settings) {
      if (!item.is_default) overrides[item.key] = item.current_value
    }
    sessionStorage.setItem(persistSettingsKey, JSON.stringify(overrides))
  }
  const identity: Identity = { stake_address: 'stake-instructor', payment_address: 'payment-fixture', username: null,
    display_name: 'Motion learner', bio: null, avatar_cid: null, visibility: null, profile_hash: null, created_at: '', updated_at: '' }
  const connection: StudioDocument<StudioConnection> = { id: 'connection-fixture', revision: 1, value: {
    id: 'connection-fixture', name: 'Fixture model', endpoint: 'http://127.0.0.1:11434', model: 'fixture-model',
    location: 'local', capability: 'text', enabled: true, has_key: false } }
  const thread: ChatThread = { id: 'thread-fixture', title: 'Sorting', title_origin: 'typed', mode: 'ask', connection_id: connection.id, model_id: null,
    revision: 1, reviewed_scope: null, created_at: '2026-11-04', updated_at: '2026-11-04' }
  const chatMessages: ChatMessage[] = []
  const chatMessage = (role: ChatMessage['role'], content: string, replyTo: string | null): ChatMessage => ({
    id: `message-${chatMessages.length + 1}`, thread_id: thread.id, position: chatMessages.length, role, reply_to: replyTo, version: 1,
    content, status: 'complete', error: null, connection_id: connection.id, connection_name: 'Fixture model', model_id: 'fixture-model',
    location: 'device', input_tokens: null, output_tokens: null, cached_input_tokens: null, sources: [], created_at: '2026-11-04', completed_at: '2026-11-04',
  })
  const prepared = (text: string): ChatPreparedMessage => ({ prepare_id: `prepare-${text.length}`, digest: 'fixture', expires_at: '2026-11-05',
    destination: { connection_id: connection.id, connection_name: 'Fixture model', location: 'device', host: '127.0.0.1', model_id: 'fixture-model' },
    items: [], omitted_turns: 0, estimated_input_tokens: 10, budget_tokens: 1000, output_reserve_tokens: 100, estimate_kind: 'conservative',
    requires_review: false, fits: true })
  for (const topic of ['bubble sort', 'insertion sort', 'merge sort']) {
    const question = chatMessage('user', `How does ${topic} work?`, null)
    chatMessages.push(question)
    // The last answer reports usage with a cached part, as a provider with
    // prompt caching does; the others report none.
    const usage = topic === 'merge sort' ? { input_tokens: 2006, output_tokens: 300, cached_input_tokens: 1920 } : {}
    chatMessages.push({ ...chatMessage('assistant', `${topic} compares neighbouring items. `.repeat(12), question.id), ...usage })
  }
  let pendingQuestion = ''

  // A live tutoring call this device is in, with the camera off.
  const call: TutoringSessionStatus = { requires_guardian: false, session_id: 'session-fixture', session_title: 'Sorting help', ticket: 'ticket-fixture',
    peers: [], video_enabled: false, audio_enabled: true, screen_sharing: false, camera_name: null, started_at: Date.now() }
  const callInfo: TutoringSessionInfo = { id: call.session_id, title: call.session_title, ticket: call.ticket, status: 'active',
    created_at: '2026-11-04', ended_at: null, kind: callKind, context_id: callKind === 'tutoring' ? null : 'interview-fixture',
    host: { did: 'did:fixture:instructor', display_name: 'Fixture instructor', username: null }, participants: [] }
  const pastCall: TutoringSessionInfo = { id: 'session-past', title: 'Graph search review', ticket: null, status: 'ended',
    created_at: '2026-11-02', ended_at: '2026-11-02', kind: 'tutoring', context_id: null,
    host: { did: 'did:fixture:tom', display_name: 'Tom Lee', username: null },
    participants: [{ did: null, display_name: 'Asha', username: null }, { did: null, display_name: 'Ravi', username: null }] }

  const interview: InterviewBundle = {
    session: { id: 'interview-fixture', title: 'Algorithms interview', objective: null, role_assessment_id: null,
      tutoring_session_id: call.session_id, status: 'live', duration_minutes: 30, retention_days: 7,
      record_audio: false, record_video: false, sentinel_enabled: false, integrity_session_id: null,
      summary: null, conclusion: null, created_at: callInfo.created_at, started_at: callInfo.created_at,
      ended_at: null, expires_at: '2026-12-12' },
    participants: [], criteria: [], transcript: [], notes: [], followups: [],
  }

  // Discussion threads: one by a named peer, one by this learner, one by someone no one has named.
  const discussion = (id: string, title: string, author_did: string, author: PersonRef, created_at: number): DiscussionItem => ({
    id, thread_id: id, parent_id: null, subject_field_id: 'cs', author_did, author,
    content: { title, body: 'Fixture discussion body', post_kind: 'text', url: null, video_cid: null, thumbnail_cid: null },
    body: tex ? TEX_MESSAGE : 'Fixture discussion body', created_at, edited: false, deleted: false, score: 3, my_vote: 0, comment_count: 1,
    reported: false, credential_proof_ids: [] })
  const discussions = [
    discussion('thread-peer', 'Which sort for nearly sorted data?', 'did:fixture:tom', { did: 'did:fixture:tom', display_name: 'Tom Lee', username: 'tom' }, 1_764_000_000),
    discussion('thread-own', 'My notes on merge sort', 'did:fixture:learner', { did: 'did:fixture:learner', display_name: 'Motion learner', username: null }, 1_763_900_000),
    discussion('thread-unnamed', 'Heaps in practice', 'did:fixture:unnamed', { did: 'did:fixture:unnamed', display_name: null, username: null }, 1_763_800_000),
  ]

  // A classroom with one channel and a short conversation.
  const classroom: Classroom = { id: 'classroom-fixture', name: 'Algorithms club', description: null, icon_emoji: null,
    owner_did: 'did:fixture:motion', invite_code: 'A1B2C3D4E5F6', invite: 'alexandria-classroom:eyJ2IjoxLCJuYW1lIjoiQWxnb3JpdGhtcyBjbHViIn0', status: 'active', created_at: '2026-11-01', updated_at: '2026-11-01',
    member_count: 7, my_role: 'owner',
    owner: { did: null, display_name: 'Fixture instructor', username: null },
    moderators: [{ did: null, display_name: 'Tom Lee', username: null }] }
  const channel: ClassroomChannel = { id: 'channel-general', classroom_id: classroom.id, name: 'general', description: null,
    channel_type: 'text', position: 0, created_at: '2026-11-01' }
  // Members and requesters as they come: named, known only by @username, or
  // with no name at all. Their DIDs must never stand in for a name.
  const member = (did: string, role: ClassroomMember['role'], display_name: string | null, username: string | null): ClassroomMember =>
    ({ classroom_id: classroom.id, did, role, display_name, username, joined_at: '2026-11-01' })
  const classroomMembers: ClassroomMember[] = [
    member('did:fixture:motion', 'owner', 'Fixture instructor', null),
    member('did:fixture:moderator-tom', 'moderator', 'Tom Lee', 'tom'),
    member('did:fixture:member-asha', 'member', 'Asha Rao', 'asha'),
    member('did:fixture:member-meera', 'member', 'Meera Iyer', 'meera'),
    member('did:fixture:member-kim', 'member', null, 'kim'),
    member('did:fixture:member-ravi', 'member', 'Ravi Menon', 'ravi'),
    member('did:fixture:member-quiet', 'member', null, null),
  ]
  const request = (id: string, did: string, display_name: string | null, username: string | null, message: string | null): JoinRequest =>
    ({ id, classroom_id: classroom.id, did, display_name, username, message, status: 'pending', reviewed_by: null,
      requested_at: '2026-11-04T09:00:00Z', reviewed_at: null })
  const classroomRequests: JoinRequest[] = [
    request('request-asha', 'did:fixture:request-asha', 'Asha Rao', 'asha', 'Hello from the maths club'),
    request('request-ravi', 'did:fixture:request-ravi', null, 'ravi', null),
    request('request-quiet', 'did:fixture:request-quiet', null, null, null),
  ]
  const chatLines: [string, string, string][] = [
    ['did:fixture:motion', 'Fixture instructor', 'Welcome to the club'],
    ['did:fixture:member-asha', 'Asha Rao', 'Hi all! Excited to be here'],
    ['did:fixture:moderator-tom', 'Tom Lee', 'Bring one sorting puzzle each week'],
    ['did:fixture:member-ravi', 'Ravi Menon', 'Does a quicksort puzzle count?'],
    ['did:fixture:member-meera', 'Meera Iyer', 'I have one with nearly sorted data'],
  ]
  const classroomMessages: ClassroomMessage[] = chatLines.map(([sender, name, content], index) => ({
    id: `classroom-message-${index + 1}`, channel_id: channel.id, classroom_id: classroom.id, sender_did: sender,
    sender_name: name, content, deleted: false, edited_at: null, sent_at: `2026-11-04T09:0${index}:00Z`, received_at: `2026-11-04T09:0${index}:00Z` }))

  // One linked child, who asked to use a remote model.
  const child: GuardianLinkInfo = { id: 'link-fixture', side: 'guardian', peer_did: 'did:fixture:child-learner-0001', peer_display_name: 'Asha',
    status: 'active', child_birthdate: '2015-03-01', created_at: '2026-11-01', last_sync_at: '2026-11-04T08:00:00Z',
    linked_from: '2026-11-01', paused_at: null, resume_from: null, link_label: 'linked_adult', peer_seen_at: null }
  // `kids2` adds a second linked child, Kabir (8), for the several-children tour stop.
  const kabir: GuardianLinkInfo = { ...child, id: 'link-fixture-2', peer_did: 'did:fixture:child-learner-0002', peer_display_name: 'Kabir', child_birthdate: '2018-06-01' }
  const links = new URLSearchParams(location.search).has('kids2') ? [child, kabir] : [child]
  const aiRequests: GuardianWardRequest[] = [{ id: 'ai-request-fixture', link_id: child.id, ward_name: 'Asha', kind: 'ai_connection',
    payload: { kind: 'ai_connection', connection_name: 'Study helper', endpoint: 'https://models.example/v1', model: 'helper-small' },
    status: 'pending', by_other: false, by_name: null, requested_at: '2026-11-04', expires_at: null, received_at: '2026-11-04',
    decided_at: null, delivered: false }]

  // The inbox: an unread offer above a read credential notice.
  const notification = (id: string, kind: AppNotification['kind'], createdAt: string, readAt: string | null): AppNotification => ({
    id, kind, title: '', body: '', route: null, source: 'local', created_at: createdAt, read_at: readAt, payload: null })
  const notifications: AppNotification[] = [
    notification('notification-offer', 'offer_sent', '2026-11-04T10:00:00Z', null),
    notification('notification-credential', 'credential_issued', '2026-11-04T09:00:00Z', '2026-11-04T09:30:00Z'),
  ]
  /** A new row the backend stores and announces. */
  function notify(kind: AppNotification['kind']): AppNotification {
    const row = notification(`notification-${notifications.length + 1}`, kind, '2026-11-04T11:00:00Z', null)
    notifications.unshift(row)
    return structuredClone(row)
  }
  /** Another window removed a row; returns the new unread count. */
  function removeNotification(kind: AppNotification['kind']): number {
    const index = notifications.findIndex(item => item.kind === kind)
    if (index >= 0) notifications.splice(index, 1)
    return notifications.filter(item => !item.read_at).length
  }

  const unexpected: string[] = []
  const answers: Record<string, unknown> = {
    get_incompatible_profile_data: null, get_profile_cleanup_required: false, list_profiles: tour ? [{ id: 'profile-motion', display_name: 'Motion learner', avatar: { kind: 'emoji', value: '🌱' }, color: '#6366f1' }] : [],
    safety_help_refresh: { contacts: [], requests: [], untested: [], can_provision: false, endpoint: null },
    get_active_profile_id: 'profile-motion', get_profile_session_token: 'session-motion', get_profile: identity,
    get_account_status: { roles, activation_state: 'active', is_minor: false },
    get_local_did: 'did:fixture:motion', 'plugin:event|listen': 1, hydrate_catalog_courses: 0,
    list_courses: courses, list_enrollments: enrollments, list_skills: skills, list_goal_templates: templates,
    get_reputation: [], get_course_completion_status: { ready: false, missing_elements: [], required_count: 0, preview: null },
    search_history_list: { searches: [], items: [] }, search_history_record: null,
    assessment_plan_goal: { steps: [] }, instructor_inbox: [], instructor_overview: [],
    list_subject_fields: [{ id: 'cs', name: 'Computer Science' }],
    discussion_access: { actor_did: 'did:fixture:learner', eligible_fields: ['cs'], governed_fields: ['cs'] }, search_catalog: [], decision_search: {},
    chat_status: { assessment_active: false }, chat_get_draft: '',
    get_wallet_info: { stake_address: 'stake-instructor', payment_address: 'payment-fixture', has_mnemonic_backup: true },
    interview_get: interview, interview_panel_status: null,
    tutoring_list_sessions: [callInfo, pastCall], tutoring_peers: [], tutoring_send_chat: null,
    classroom_list: [classroom], classroom_get: classroom, classroom_list_channels: [channel], classroom_get_active_call: null, classroom_list_join_requests: classroomRequests, classroom_subscribe: null,
    classroom_list_members: classroomMembers, classroom_list_joins: [], classroom_update: classroom,
    studio_get_course: { id: 'studio-course-sorting', revision: 1, value: { audience: '', prerequisites: '', outcome: '', initial_prompt: '',
      sources: [], tutor: { enabled: false, guidance: 'socratic', initial_prompt: '' } } },
    studio_list_lesson_feedback: [], studio_list_drafts: [], get_course_completion_policy: null,
    family_planner_week: familyPlannerFixture(),
    guardian_list_local_notebooks: [], guardian_list_activity_items: [],
    safety_inbox: [], safety_family_available: false,
    guardian_get_notebook: { display_name: 'Asha', cover: { cover_preset: 'paper_fox', cover_image: null, cover_story: '', accent_color: 'copper', chart_pattern: 'solid' }, highlight: null, last_received_at: null, recommendation: null },
    guardian_list_links: links, guardian_get_child_activity: [], guardian_sync_now: 0,
    resolve_display_names: {}, resolve_profiles: {},
    course_notes_list_all: [{ id: 'note-1', course_id: 'course-sorting', course_title: 'Sorting algorithms', element_id: 'reading-1', element_title: 'Insertion sort',
      title: null, body: 'Insertion sort keeps the left side sorted.', origin: 'learner', anchor_kind: 'lesson', anchor_label: null, anchor_subscreen: null,
      video_timestamp_seconds: null, created_at: '2026-11-04', updated_at: '2026-11-04' }],
    notebook_questions: [{ id: 'recall-1', question_text: 'Why is merge sort stable?', course_id: 'course-sorting', element_id: 'reading-1', lesson_title: 'Merge sort' }],
    chat_list_artifacts: [],
    hiring_interviews: { items: [], problems: [] }, hiring_offers: { items: [], problems: [] }, hiring_history: [], interview_panel_seats: [],
    list_discussions: discussions, list_opinions: [],
  }

  let searchPackReady = previewPack === 'ready'

  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    switch (command) {
      case 'list_instructor_courses': {
        if (args?.did === 'did:fixture:unavailable') {
          await new Promise(resolve => setTimeout(resolve, 650))
          throw new Error('Course release unavailable')
        }
        return courses.flatMap(item => {
          const example = teachingSeeds && typeof args?.did === 'string' && args.did.startsWith('did:example:')
          if (example ? item.status !== 'draft' : item.status !== 'published') return []
          const exampleOwner = item.author_address.startsWith('dev-seed-person-')
            ? item.author_address.replace('dev-seed-person-', 'did:example:alexandria-dev-seed-')
            : null
          const owner = { did: item.creator_did ?? exampleOwner, display_name: item.author_name, username: item.author_username }
          const instructor = [owner, ...(item.co_instructors ?? [])].find(person => person.did === args?.did)
          return instructor ? [{ course_id: item.id, title: item.title, kind: item.kind, instructor }] : []
        })
      }
      case 'developer_access': return { test_data: developerBuild || publishedTestData, tools: developerBuild }
      case 'dev_seed_catalog': return { enabled: developerBuild || publishedTestData, resources: publishedTestData ? [
        { id: 'thread:example', title: 'Example discussion', category: 'Discussions', description: 'Example post', dependencies: [], installed: false },
        { id: 'joined-classroom:example', title: 'Example class', category: 'Classes', description: 'A class to look at', dependencies: [], installed: false },
      ] : [] }
      case 'keyword_search': return args?.query === 'sort alg' ? [
        { kind: 'course', id: courses[0]!.id, title: courses[0]!.title },
        { kind: 'skill', id: skills[0]!.id, title: skills[0]!.name },
      ] : []
      case 'meaning_search': {
        const match = searchPackReady && args?.query === 'Sroting'
        const hits = match ? [{ kind: 'skill', id: skills[0]!.id, title: 'Sorting', layer: 'meaning' }] : []
        return { hits, used_meaning: match, corrected_query: match ? 'Sorting' : null }
      }
      case 'claim_search_pack_offer': {
        const seen = settings.find(item => item.key === 'ui.search_pack_offer_seen')
        if (!seen || searchPackReady || seen.current_value === 'true') return null
        seen.current_value = 'true'
        return 135_137_323
      }
      case 'search_pack_status': return { state: searchPackReady ? 'ready' : 'absent', size_bytes: 135_137_323 }
      case 'search_pack_install':
        if (!args?.allowMetered) return previewPack === 'unknown-cost' ? 'unknown_cost' : 'needs_consent'
        searchPackReady = true
        return 'installed'
      case 'search_pack_remove':
        searchPackReady = false
        return null
      case 'list_settings': return structuredClone(settings)
      case 'set_setting': {
        const found = settings.find(item => item.key === args?.key)
        if (found) {
          found.current_value = String(args?.value)
          found.is_default = found.current_value === found.default_value
          persistSettings()
        }
        return null
      }
      case 'reset_setting': {
        const found = settings.find(item => item.key === args?.key)
        if (found) {
          found.current_value = found.default_value
          found.is_default = true
          persistSettings()
        }
        return null
      }
      case 'get_course': return [...courses, open, course('course-mixed', 'Sorting practice', 'course')].find(item => item.id === args?.courseId) ?? null
      case 'reusable_lessons': return elements.filter(item => item.chapter_id === 'chapter-open').map(item => ({ id: item.id, title: item.title,
        refusal: item.sources?.some(s => s.use === 'permission') ? 'permission' : null,
        credit: { kind: 'course', title: item.title, authors: open.author_name, licence: open.licence, use: 'adapted',
          ref: { course_id: open.id, course_title: open.title, document: open.content_cid, lesson_id: item.id } } }))
      case 'reuse_lessons': return args?.targetCourseId ?? 'course-sorting'
      case 'list_course_timings': return courseTimings()
      case 'list_chapters': return chapters.filter(item => item.course_id === args?.courseId)
      case 'list_elements': return elements.filter(item => item.chapter_id === args?.chapterId)
      // The resume order the backend owns, over lessons with no progress: the
      // lesson the URL names, the last lesson opened, the first lesson.
      case 'resume_lesson': {
        const lessons = chapters.filter(chapter => chapter.course_id === args?.courseId)
          .flatMap(chapter => elements.filter(item => item.chapter_id === chapter.id))
        const last = enrollments.find(item => item.course_id === args?.courseId)?.last_element_id
        const lesson = lessons.find(item => item.id === args?.elementId) ?? lessons.find(item => item.id === last) ?? lessons[0]
        return lesson ? { chapter_id: lesson.chapter_id, element_id: lesson.id } : null
      }
      case 'content_resolve_text':
        if (args?.identifier !== 'fixture-insertion-sort') return null
        await new Promise(resolve => setTimeout(resolve, 150))
        return fetchedReading
      case 'get_reading_position': return readingPositions.get(String(args?.elementId)) ?? null
      case 'save_reading_position':
        readingPositions.set(String(args?.elementId), Number(args?.scrollTop))
        return null
      case 'clear_reading_position':
        readingPositions.delete(String(args?.elementId))
        return null
      case 'get_progress': {
        const completed = args?.enrollmentId === 'enrollment-graphs' && homeHistory
          ? [...history.keys()].filter(id => id !== 'reading-1')
          : completedReadings
        return Array.from(completed, element_id => ({
          element_id, status: 'completed', completed_at: history.get(element_id) ?? '2026-11-01T12:00:00Z',
        }))
      }
      case 'update_progress': {
        const req = args?.req as { element_id: string, status: string }
        if (req.status === 'completed') {
          completedReadings.add(req.element_id)
          readingPositions.delete(req.element_id)
        }
        return null
      }
      case 'record_last_lesson': {
        const found = enrollments.find(item => item.id === args?.enrollmentId)
        if (found) {
          found.last_element_id = String(args?.elementId)
          if (resume) {
            found.last_activity_at = new Date().toISOString()
            enrollments.splice(enrollments.indexOf(found), 1)
            enrollments.unshift(found)
          }
        }
        return null
      }
      case 'create_element': {
        const req = args?.req as { title: string, element_type: string }
        const created: Element = { id: `element-${elements.length + 1}`, chapter_id: String(args?.chapterId), title: req.title,
          element_type: req.element_type, content_inline: null, content_cid: null, position: elements.length, duration_seconds: null }
        elements.push(created)
        return structuredClone(created)
      }
      case 'resolve_goal': return { label: 'Data engineer', goal_skill_ids: ['skill-searching'], suggestions: [], resolution_provenance: 'template', taxonomy_version: 'fixture' }
      case 'studio_get_tutor_policy': return { enabled: args?.courseId === 'course-sorting', guidance: 'socratic', initial_prompt: '' }
      case 'studio_get_tutor_thread': return { provider_location: 'local', thread: {
        id: 'lesson-thread', course_id: args?.courseId, element_id: args?.elementId, connection_id: connection.id, messages: [],
      } }
      case 'list_element_skill_tags': return args?.elementId === 'reading-1' ? [{ skill_id: 'skill-sorting', skill_name: 'Sorting' }] : []
      case 'studio_list_connections': return [connection]
      case 'chat_create_thread': return thread
      case 'chat_list_threads': return [thread]
      case 'chat_prepare_message':
        pendingQuestion = String(args?.text ?? '')
        return prepared(pendingQuestion)
      case 'chat_start_run': {
        const question = chatMessage('user', pendingQuestion, null)
        chatMessages.push(question)
        const answer = chatMessage('assistant', 'A stable sort keeps equal items in their original order.', question.id)
        chatMessages.push(answer)
        return { run_id: `run-${answer.id}`, thread_id: thread.id, user_message: question, assistant_message: answer, existing: false }
      }
      case 'chat_get_thread': return { thread, messages: structuredClone(chatMessages), bindings: [], practice: [], memory_proposals: [], artifacts: [], active_run_id: null }
      case 'tutoring_status': return inCall ? structuredClone(call) : null
      case 'tutoring_toggle_audio': call.audio_enabled = Boolean(args?.enable); return call.audio_enabled
      case 'tutoring_toggle_video': call.video_enabled = Boolean(args?.enable); return call.video_enabled
      case 'classroom_join_with_invite': throw new Error('not a classroom invite')
      case 'classroom_get_messages': {
        // "Load earlier messages" asks for what came before the oldest shown.
        if (!args?.beforeId) return structuredClone(classroomMessages)
        return [{ ...classroomMessages[0]!, id: 'classroom-message-earlier', content: 'An earlier hello', sent_at: '2026-11-04T08:00:00Z', received_at: '2026-11-04T08:00:00Z' }]
      }
      case 'classroom_send_message': {
        const sent: ClassroomMessage = { ...classroomMessages[0]!, id: `classroom-message-${classroomMessages.length + 1}`,
          sender_did: 'did:fixture:motion', content: String(args?.content), sent_at: '2026-11-04T09:30:00Z', received_at: '2026-11-04T09:30:00Z' }
        classroomMessages.push(sent)
        return structuredClone(sent)
      }
      case 'guardian_get_notebook': return { display_name: args?.linkId === 'link-fixture-2' ? 'Kabir' : 'Asha',
        cover: { cover_preset: args?.linkId === 'link-fixture-2' ? 'stars' : 'paper_fox', cover_image: null, cover_story: '', accent_color: args?.linkId === 'link-fixture-2' ? 'teal' : 'copper', chart_pattern: 'solid' },
        highlight: null, last_received_at: null, recommendation: null }
      case 'guardian_list_requests': return structuredClone(aiRequests)
      case 'guardian_answer_request': {
        const found = aiRequests.find(item => item.id === args?.requestId)
        const status = args?.answer === 'allow' ? 'approved' : args?.answer === 'decline' ? 'declined' : 'withdrawn'
        if (found) Object.assign(found, { status, decided_at: '2026-11-04' })
        return true
      }
      case 'notifications_list': return structuredClone(notifications)
      case 'notifications_unread_count': return notifications.filter(item => !item.read_at).length
      case 'compute_learning_path': return { steps: [], total: 1, earned_count: 0, goal_skill_ids: args?.goalSkillIds ?? [] }
    }
    if (command in answers) return structuredClone(answers[command])
    unexpected.push(command)
    return command.startsWith('list_') || command.endsWith('_list') ? [] : null
  }
  return { invoke, unexpected, notify, removeNotification }
}

/** `&tex=1`: a Markdown lesson, a quiz and discussions that hold formulas. */
const TEX_LESSON = String.raw`## How long does bubble sort take?

Take a list of $n$ items. The first pass makes $n-1$ comparisons, the next makes $n-2$, and so on. Added together:

$$T(n) = \sum_{k=1}^{n-1} k = \frac{n(n-1)}{2} = O(n^2)$$

So **ten times the items** is about a hundred times the work.

| Items | Comparisons |
|---|---|
| $10$ | $45$ |
| $n$ | $\tfrac{1}{2}n(n-1)$ |

A long one scrolls by itself: $a_1 + a_2 + a_3 + a_4 + a_5 + a_6 + a_7 + a_8 + a_9 + a_{10} + a_{11} + a_{12} + a_{13} + a_{14} + a_{15} + a_{16} + a_{17} + a_{18} + a_{19} + a_{20}$.

The number of swaps $s$ depends on how the list starts:

$$
s = \begin{cases} 0 & \text{already in order} \\ \frac{n(n-1)}{2} & \text{in reverse order} \end{cases}
$$

A server might cost $5 one day and $10 the next. This one is broken: $\frac{1}$.
`
const TEX_MESSAGE = String.raw`Merge sort is $O(n \log_2 n)$ even then. $\kern-60em\text{Moved away}$

\[ \int_0^1 x^2 \, dx = \tfrac{1}{3} \]`
