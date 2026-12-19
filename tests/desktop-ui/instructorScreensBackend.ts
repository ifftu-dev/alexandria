// Instructor screens: courses with and without covers, a teaching team, an
// inbox, people to find, and the new-course flows. Wraps the app-layout
// backend (`?instructorScreens` on the fixture URL).
import type { Course, CourseOverview, CourseStaffList, CourseStaffMembership, InboxItem, PublicProfile } from '@/types'

type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>

export interface InstructorScreensCall { command: string, args?: Record<string, unknown> }

/** The local profile; matches the app-layout backend's `get_local_did`. */
const ME = 'did:fixture:motion'
const STAKE = 'stake-instructor'
/** Only reachable by a pasted ID: its owner answers "private". */
export const PRIVATE_DID = 'did:key:z6MkhaXgBZDvotDkL5257faiztiGiC2QtKLGpbnnEGta2doK'
export const TA_DID = 'did:key:z6MkpTHR8VNsBxYAAWHut2Geadd9jSwuBV8xRoAnwWsdvktH'

const caps = (role: 'owner' | 'teaching_assistant' | 'co_instructor') => ({
  role, can_review: true, can_manage_staff: role !== 'teaching_assistant', can_manage_co_instructors: role === 'owner',
  can_release_grades: role !== 'teaching_assistant', can_edit_course: role !== 'teaching_assistant',
})

const profile = (did: string, display_name: string, username: string | null): PublicProfile =>
  ({ did, display_name, username, bio: null, avatar_cid: null })

export async function instructorScreens(base: Invoke, calls: InstructorScreensCall[]): Promise<Invoke> {
  const corpus = await fetch('/demo-world/content/courses.json').then(r => r.json()) as { courses: { id: string, thumbnail_svg?: string }[] }
  const svg = (id: string) => corpus.courses.find(c => c.id === id)?.thumbnail_svg ?? null
  const tom = profile('did:fixture:tom', 'Tom Lee', 'tom')
  const asha = profile('did:fixture:asha', 'Asha Rao', 'asha')
  const ashok = profile('did:fixture:ashok', 'Ashok Menon', 'ashok_m')
  const motion = profile(TA_DID, 'Motion Okafor', 'motion')
  const ravi = profile(PRIVATE_DID, 'Ravi Kumar', null)
  const publicPeople = [asha, ashok, tom, motion]

  const mk = (id: string, title: string, demo: string | null, o: Partial<Course> = {}): Course => ({
    id, title, kind: 'course', description: 'Fixture learning content', author_address: STAKE, author_name: 'Motion learner',
    creator_did: ME, author_username: null, co_instructors: [],
    content_cid: null, thumbnail_cid: null, thumbnail_svg: demo ? svg(demo) : null, tags: null, skill_ids: [],
    version: 1, status: 'published', published_at: '2026-11-01', on_chain_tx: null, created_at: '2026-11-01', updated_at: '2026-12-10', ...o,
  } as Course)
  const courses: Course[] = [
    mk('c-algo', 'Algorithms & Data Structures 101', 'course_algo_101', { co_instructors: [tom], updated_at: '2026-12-17' }),
    mk('c-crypto', 'Applied Cryptography', 'course_crypto_101', { updated_at: '2026-12-15' }),
    mk('c-ml', 'Machine Learning Foundations', 'course_ml_foundations', { status: 'draft', updated_at: '2026-12-18' }),
    mk('t-bigo', 'Big-O in 8 Minutes', 'course_tut_bigO', { kind: 'tutorial', updated_at: '2026-12-08' }),
    mk('c-discrete', 'Discrete Mathematics for Computing', 'course_math_discrete', { status: 'draft', updated_at: '2026-12-05' }),
    // No saved cover: shown with the cover generated from its id.
    mk('c-botany', 'Field botany', null, { status: 'draft', updated_at: '2026-12-02' }),
    // Assigned to me by other owners.
    mk('c-ux', 'UX Design: Research to Prototype', 'course_ux_design', { author_address: 'stake-asha', author_name: 'Asha Rao', creator_did: asha.did, author_username: 'asha' }),
    mk('c-civics', 'Civic Sense for the Global South', null, { author_address: 'stake-tom', author_name: 'Tom Lee', creator_did: tom.did, author_username: 'tom' }),
  ]
  const ov = (id: string, e: number, d: number, s: number | null, p: number, last: string | null): CourseOverview => {
    const c = courses.find(x => x.id === id)!
    return { course_id: id, title: c.title, kind: c.kind, status: c.status, enrollment_count: e, completed_count: d, avg_score: s, last_activity: last, pending_reviews: p }
  }
  const overview = [
    ov('c-algo', 128, 41, 0.82, 3, '2026-12-18 16:40'), ov('c-crypto', 57, 12, 0.76, 1, '2026-12-17 09:12'),
    ov('t-bigo', 214, 160, null, 0, '2026-12-16 20:03'), ov('c-ml', 0, 0, null, 0, null),
    ov('c-discrete', 0, 0, null, 0, null), ov('c-botany', 0, 0, null, 0, null),
  ]
  const memberships: CourseStaffMembership[] = [
    ...courses.filter(c => c.creator_did === ME).map(c => ({ course_id: c.id, course_title: c.title, owner_did: ME, capabilities: caps('owner') })),
    { course_id: 'c-ux', course_title: 'UX Design: Research to Prototype', owner_did: asha.did, capabilities: caps('teaching_assistant') },
    { course_id: 'c-civics', course_title: 'Civic Sense for the Global South', owner_did: tom.did, capabilities: caps('co_instructor') },
  ] as CourseStaffMembership[]
  const staff: CourseStaffList = { owner_public_key_hex: '', signature_hex: '', payload: {
    format_version: 1, course_id: 'c-algo', owner_did: ME, version: 3, updated_at: '2026-12-10',
    entries: [
      { staff_did: tom.did, role: 'co_instructor', can_release_grades: true, granted_at: '2026-11-03' },
      { staff_did: TA_DID, role: 'teaching_assistant', can_release_grades: false, granted_at: '2026-11-20' },
    ] } } as CourseStaffList
  const inbox = [
    { kind: 'irl_submission', id: 'i1', target_id: 'a1', title: 'Field notes: label the taproot', subtitle: 'IRL Review', created_at: '2026-12-19 08:10:00', course_id: 'c-botany', review_course_id: 'c-botany', reviewer_did: null, review_reason: null },
    { kind: 'irl_submission', id: 'i2', target_id: 'a2', title: 'Build a min-heap by hand', subtitle: 'IRL Review', created_at: '2026-12-18 15:30:00', course_id: 'c-algo', review_course_id: 'c-algo', reviewer_did: TA_DID, review_reason: 'escalated' },
    { kind: 'irl_submission', id: 'i3', target_id: 'a3', title: 'Explain a hash collision', subtitle: 'IRL Review', created_at: '2026-12-17 11:00:00', course_id: 'c-crypto', review_course_id: 'c-crypto', reviewer_did: ME, review_reason: null },
    { kind: 'irl_submission', id: 'i4', target_id: 'a4', title: 'Usability test notes', subtitle: 'IRL Review', created_at: '2026-12-16 10:00:00', course_id: 'c-ux', review_course_id: 'c-ux', reviewer_did: null, review_reason: null },
  ] as InboxItem[]
  const known = [profile(ME, 'Motion learner', null), tom, asha, ashok, motion, ravi]
  const nameOf = (did: string) => known.find(p => p.did === did)

  let made = 0
  return async (command, args) => {
    calls.push({ command, args: structuredClone(args) })
    switch (command) {
      case 'get_local_did': return ME
      case 'list_courses': return structuredClone(courses)
      case 'get_course': return structuredClone(courses.find(c => c.id === args?.courseId)) ?? base(command, args)
      case 'instructor_overview': return structuredClone(overview)
      case 'instructor_inbox': return structuredClone(inbox)
      case 'course_staff_list_my_courses': return structuredClone(memberships)
      case 'course_staff_get_list': {
        const list = structuredClone(staff)
        list.payload.course_id = String(args?.courseId)
        if (args?.courseId !== 'c-algo') list.payload.entries = []
        return list
      }
      case 'course_staff_set_member': {
        const entry = { staff_did: String(args?.staffDid), role: args?.role, can_release_grades: !!args?.canReleaseGrades, granted_at: '2026-12-19' } as CourseStaffList['payload']['entries'][number]
        staff.payload.entries = [...staff.payload.entries.filter(e => e.staff_did !== entry.staff_did), entry]
        return structuredClone(staff)
      }
      case 'resolve_display_names': return Object.fromEntries(((args?.dids as string[]) ?? []).flatMap(d => {
        const p = nameOf(d)
        return p?.display_name ? [[d, p.display_name]] : []
      }))
      case 'resolve_profiles': return Object.fromEntries(((args?.dids as string[]) ?? []).flatMap(d => {
        const p = nameOf(d)
        return p ? [[d, { username: p.username, display_name: p.display_name }]] : []
      }))
      case 'search_people': {
        const q = String(args?.query ?? '').toLowerCase()
        const hits = publicPeople.filter(p => !q || p.username?.startsWith(q) || p.display_name?.toLowerCase().includes(q))
        return structuredClone(hits.slice(0, Number(args?.limit ?? 8)))
      }
      case 'fetch_user_profile': {
        if (args?.did === PRIVATE_DID) throw new Error('this profile is private')
        const hit = publicPeople.find(p => p.did === args?.did || (args?.username && p.username === args.username))
        if (!hit) throw new Error('profile not found')
        return structuredClone(hit)
      }
      case 'create_course': {
        const req = args?.req as Partial<Course>
        const course = mk(`new-course-${++made}`, String(req.title), null, { ...req, status: 'draft' })
        courses.unshift(course)
        return structuredClone(course)
      }
      case 'create_chapter': return { id: `chapter-${++made}`, course_id: args?.courseId, title: (args?.req as { title: string }).title, description: null, position: made }
      case 'create_element': return { id: `element-${++made}`, chapter_id: args?.chapterId, ...(args?.req as object) }
      case 'copy_course_into_chapter': return { id: `chapter-${++made}`, course_id: args?.targetCourseId, title: 'Big-O in 8 Minutes', description: null, position: 0 }
    }
    return base(command, args)
  }
}
