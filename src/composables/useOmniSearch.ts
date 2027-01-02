// The palette: one field that goes to a place (Go to) or runs a command
// (Commands), with a second step for commands that ask which.

import { ref, shallowRef, computed, readonly } from 'vue'
import { i18n } from '@/i18n'
import type { ThumbCourse } from '@/components/course/CourseThumb.vue'
import { listCommands, named, type Command, type CommandChoice } from '@/composables/useCommands'
import { useCourseTimings } from '@/composables/useCourseTimings'
import { activeKeys } from '@/composables/useKeyboardShortcuts'
import { belongsTo, NAV_DESTINATIONS, type NavDestination } from '@/composables/useNavigationLayout'
import { useP2P } from '@/composables/useP2P'
import { useSetting } from '@/composables/useSettings'
import { useWorkspace } from '@/composables/useWorkspace'
import { resumeCourses } from '@/utils/resumeCourses'
import { FOUND_ELSEWHERE, matchTitle } from '@/utils/titleMatch'
import { WORKSPACES } from '@/workspaces/registry'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import {
  closePalettePack, dismissPackOffer, installOfferedPack, meaningPreviewEnabled,
  openPalettePack, packOffer,
} from './paletteSearchPack'
import { courseLead, courseTeamNames, personName } from '@/utils/byline'
import type {
  CatalogEntry, Classroom, Course, DecisionJudgment, Enrollment, LessonTitle, NotesPage, OpenedItem, PublicProfile,
  SearchHistory, SkillInfo,
} from '@/types'

export type PaletteMode = 'go' | 'commands'

/** Anything the palette can open. Notes and people are private: they are never remembered. */
export type PlaceKind = OpenedItem['kind'] | 'note' | 'person'

export interface PaletteRow {
  id: string
  type: PlaceKind | 'search' | 'command' | 'choice'
  title: string
  /** Other words that find it. */
  words?: string
  subtitle?: string
  /** The person the subtitle names first, whose online dot leads it. */
  person_did?: string
  meaning?: true
  /** An emoji. */
  icon?: string
  /** 24px outline path, for a page or a command. */
  symbol?: string
  cover?: ThumbCourse
  route?: string
  /** The keys that run this command without the palette. */
  keys?: string
  /** Choosing it asks which, in the same box. */
  asks?: true
}

/** A place found by a search. */
export interface OmniSearchResult extends PaletteRow {
  type: PlaceKind
  route: string
}

export interface PaletteGroup {
  type: 'continueLearning' | 'jumpBackIn' | 'recentSearches' | 'bestMatches' | 'recentlyUsed' | 'commands' | 'choices'
  label: string
  /** Its rows can be forgotten one by one. */
  remembered?: true
  items: PaletteRow[]
}

interface KeywordHit {
  kind: SearchedKind
  id: string
  title: string
}

interface LocalHit extends KeywordHit {
  layer?: 'meaning' | 'keyword' | 'substring'
}

interface MeaningResults {
  hits: LocalHit[]
  used_meaning: boolean
  corrected_query: string | null
}

/** The kinds the search indexes rank, and the only ones the optional check sees. */
const SEARCHED_KINDS = ['skill', 'course', 'catalog', 'classroom'] as const
type SearchedKind = (typeof SEARCHED_KINDS)[number]
const isSearched = (item: OmniSearchResult) => (SEARCHED_KINDS as readonly string[]).includes(item.type)

const PER_DOMAIN_LIMIT = 5
const CANDIDATE_LIMIT = 20
const DEBOUNCE_MS = 150
/** How long Clear all keeps the cleared rows in memory for Undo. */
const UNDO_WINDOW_MS = 6000

export type HistoryCell = 'item' | 'remove'

/** What the palette last did to the history, for its status region. */
export type OmniAnnouncement = { kind: 'removed'; title: string } | { kind: 'cleared' }

// Discard the old, unencrypted cache left by earlier builds.
try { window.localStorage.removeItem('alexandria:omni-search-recents') } catch { /* Storage may be disabled. */ }

// ── Singleton state ────────────────────────────────────────────────

const isOpen = ref(false)
const query = ref('')
const mode = ref<PaletteMode>('go')
/** The command asking which, and what to return to. */
const step = shallowRef<{ command: Command, query: string, index: number, choices: CommandChoice[], placeholder: string } | null>(null)
/** The commands on offer while the list shows; a page's own join once it has loaded. */
const commandList = computed<Command[]>(() => isOpen.value && mode.value === 'commands' ? listCommands() : [])
/** The last three commands used since unlock. */
const usedCommands = ref<string[]>([])
/** An assessment or interview is open, so the palette stays shut. */
const blocked = ref(false)
/** What the learner is taking, read when the palette opens. */
const library = shallowRef<{ courses: Course[], enrollments: Enrollment[], lessons: LessonTitle[] }>({ courses: [], enrollments: [], lessons: [] })
const results = shallowRef<OmniSearchResult[]>([])
const correctedQuery = ref<string | null>(null)
const loading = ref(false)
const selectedIndex = ref(0)
const history = ref<SearchHistory>({ searches: [], items: [] })
const coarsePointer = ref(false)
/** The highlighted row's cell: its text, or its remove button. */
const activeCell = ref<HistoryCell>('item')
const announcement = ref<OmniAnnouncement | null>(null)
/** The rows Clear all removed, held in memory only while Undo is offered, exactly as the backend returned them. */
const cleared = shallowRef<{ history: SearchHistory, commands: string[] } | null>(null)
const rememberRecent = useSetting<boolean>('search.remember_recent')
let undoTimer: ReturnType<typeof setTimeout> | null = null
let pendingRecord: Promise<unknown> | undefined

let debounceTimer: ReturnType<typeof setTimeout> | null = null
let interactionToken = 0
let activeQueryToken = 0
let profileGeneration = 0
let libraryLoad = 0

function dropUndo() {
  if (undoTimer) clearTimeout(undoTimer)
  undoTimer = null
  cleared.value = null
}

// ── Public composable ──────────────────────────────────────────────

export function useOmniSearch() {
  const { invoke } = useLocalApi()

  const { t } = i18n.global
  const { status: p2p } = useP2P()
  const { timingFor, refresh: refreshTimings } = useCourseTimings()
  const { added } = useWorkspace()
  const offline = computed(() => p2p.value?.is_running === false)

  const resumable = computed(() => resumeCourses(library.value.courses, library.value.enrollments, timingFor))

  const pages = computed<OmniSearchResult[]>(() => [
    ...NAV_DESTINATIONS
      .filter(page => page.id !== 'more' && added.value.some(workspace => belongsTo(page, workspace)))
      .map(page => pageToResult(page)),
    { id: 'page:notebook', type: 'page', ...named('omni.notebook'), subtitle: t(WORKSPACES.learn.nameKey), symbol: NOTE_SYMBOL, route: '/learning/notebook' },
  ])

  const places = computed<PaletteGroup[]>(() => {
    if (query.value.trim()) return [{ type: 'bestMatches', label: t('omni.bestMatches'), items: results.value }]
    const next = resumable.value[0]
    return [
      {
        type: 'continueLearning',
        label: t('omni.continueLearning'),
        items: next ? [{
          id: `next:${next.course.id}`,
          type: 'lesson',
          title: next.progress?.next_element_title ?? next.course.title,
          subtitle: next.progress?.next_element_title ? next.course.title : undefined,
          cover: next.course,
          route: learnRoute(next.course.id, next.progress?.next_element_id),
        }] : [],
      },
      { type: 'jumpBackIn', label: t('omni.jumpBackIn'), remembered: true, items: history.value.items.flatMap(reopen).slice(0, 3) },
      {
        type: 'recentSearches',
        label: t('omni.recentSearches'),
        remembered: true,
        items: history.value.searches.slice(0, coarsePointer.value ? 5 : 8).map(row => ({ type: 'search', id: row.id, title: row.query })),
      },
    ]
  })

  const actions = computed<PaletteGroup[]>(() => {
    const q = query.value.trim()
    if (step.value) {
      const rows = step.value.choices.map<PaletteRow>(choice => ({
        id: choice.id, type: 'choice', title: choice.title, subtitle: choice.subtitle, cover: choice.cover, symbol: choice.icon,
      }))
      return [{ type: 'choices', label: step.value.command.title.replace(/…$/, ''), items: q ? byTitle(q, rows) : rows }]
    }
    const rows = commandList.value.map(command => ({
      id: command.id,
      type: 'command' as const,
      title: command.title,
      symbol: command.icon,
      keys: activeKeys(command.id) || undefined,
      asks: typeof command.run === 'function' ? undefined : true as const,
      words: command.words,
      group: command.group,
    }))
    if (q) return [{ type: 'commands', label: t('omni.commands'), items: byTitle(q, rows).map(row => ({ ...row, subtitle: row.group })) }]
    const used = usedCommands.value.flatMap(id => rows.find(row => row.id === id) ?? [])
    const rest = rows.filter(row => !used.includes(row))
    return [
      { type: 'recentlyUsed', label: t('omni.recentlyUsed'), items: used },
      ...[...new Set(rest.map(row => row.group))].map(group => ({
        type: 'commands' as const, label: group, items: rest.filter(row => row.group === group),
      })),
    ]
  })

  const groupedItems = computed(() => (mode.value === 'go' ? places.value : actions.value).filter(group => group.items.length))
  const visibleItems = computed(() => groupedItems.value.flatMap(group => group.items))

  async function loadHistory() {
    const token = activeQueryToken
    try {
      if (pendingRecord) await pendingRecord
      if (token !== activeQueryToken) return
      const rows = await invoke<SearchHistory>('search_history_list')
      if (token === activeQueryToken) history.value = rows
    } catch { /* A locked profile has no visible history. */ }
  }

  async function loadLibrary() {
    const load = ++libraryLoad
    void refreshTimings()
    const [courses, enrollments, lessons] = await Promise.all([
      invoke<Course[]>('list_courses').catch(() => []),
      invoke<Enrollment[]>('list_enrollments').catch(() => []),
      invoke<LessonTitle[]>('lesson_titles').catch(() => []),
    ])
    if (load === libraryLoad && isOpen.value) library.value = { courses, enrollments, lessons }
  }

  function open(next: PaletteMode = 'go') {
    if (blocked.value) return
    if (isOpen.value) return show(next)
    openPalettePack()
    isOpen.value = true
    coarsePointer.value = window.matchMedia?.('(pointer: coarse)').matches ?? false
    void loadLibrary()
    show(next)
  }

  /** Opens one of the two lists, with this text in the field. */
  function show(next: PaletteMode, text = '') {
    step.value = null
    mode.value = next
    setQuery(text)
  }

  /** From a command's choices to the commands as they were, and from there to Go to. */
  function back() {
    const from = step.value
    if (!from) return show('go')
    step.value = null
    setQuery(from.query)
    selectedIndex.value = from.index
  }

  function close() {
    closePalettePack()
    mode.value = 'go'
    step.value = null
    library.value = { courses: [], enrollments: [], lessons: [] }
    correctedQuery.value = null
    loading.value = false
    activeQueryToken += 1
    isOpen.value = false
    dropUndo()
    announcement.value = null
    activeCell.value = 'item'
    history.value = { searches: [], items: [] }
    loading.value = false
    query.value = ''
    results.value = []
    selectedIndex.value = 0
    if (debounceTimer) {
      clearTimeout(debounceTimer)
      debounceTimer = null
    }
  }

  function setQuery(q: string) {
    if (mode.value === 'go' && q.startsWith('>')) return show('commands', q.slice(1).trimStart())
    correctedQuery.value = null
    activeQueryToken += 1
    query.value = q
    results.value = []
    history.value = { searches: [], items: [] }
    selectedIndex.value = 0
    activeCell.value = 'item'
    if (debounceTimer) clearTimeout(debounceTimer)
    loading.value = false
    if (mode.value === 'commands') return
    const trimmed = q.trim()
    if (!trimmed) {
      if (isOpen.value) void loadHistory()
      return
    }
    // Pages and lessons are already here, so they show at once.
    results.value = bestMatches(trimmed, [], nearby())
    loading.value = true
    const interaction = interactionToken
    debounceTimer = setTimeout(() => {
      void runQuery(trimmed, interaction)
    }, DEBOUNCE_MS)
  }

  /** Move the selected index by +1 or -1 with wrap-around. */
  function navigate(direction: 1 | -1) {
    interactionToken += 1
    const total = visibleItems.value.length
    if (total === 0) return
    const next = (selectedIndex.value + direction + total) % total
    selectedIndex.value = next
    if (!remembers(next)) activeCell.value = 'item'
  }

  /** Whether this row is a remembered one, which can be forgotten. */
  const remembers = (index: number) =>
    groupedItems.value.some(group => group.remembered && group.items.includes(visibleItems.value[index]!))

  /** Choose the highlighted row: a route to open, something to run, or null when the palette stays open. */
  function select(): PaletteOutcome {
    return selectAt(selectedIndex.value)
  }

  /** Choose a row by index (used on click). */
  function selectAt(index: number): PaletteOutcome {
    const item = visibleItems.value[index]
    if (!item) return null
    if (item.type === 'search') {
      setQuery(item.title)
      return null
    }
    if (item.type === 'choice') {
      const choice = step.value!.choices.find(one => one.id === item.id)!
      use(step.value!.command.id)
      close()
      return choice.run
    }
    if (item.type === 'command') {
      const command = commandList.value.find(one => one.id === item.id)!
      if (typeof command.run === 'function') {
        use(command.id)
        close()
        return command.run
      }
      const choices = command.run.choices()
      step.value = { command, query: query.value, index, choices, placeholder: command.run.placeholder }
      setQuery('')
      return null
    }
    if (item.type !== 'note' && item.type !== 'person' && !item.id.startsWith('next:')) {
      const { type: kind, id, title, route, subtitle, icon } = item
      pendingRecord = invoke('search_history_record', {
        query: query.value.trim() || null, item: { id, kind, title, route, subtitle, icon },
      }).catch(() => { /* Navigation still works when history is unavailable. */ })
    }
    close()
    return item.route ?? null
  }

  function use(id: string) {
    if (rememberRecent.ref.value === false) return
    usedCommands.value = [id, ...usedCommands.value.filter(other => other !== id)].slice(0, 3)
  }

  /**
   * Forget one remembered row (the highlighted one by default). The next
   * kept row fills its group, and the highlight stays on the row that took
   * its place, or moves to the previous one at the end. No Undo.
   */
  async function remove(index = selectedIndex.value) {
    const row = visibleItems.value[index]
    if (!row || !remembers(index)) return
    const token = activeQueryToken
    history.value = row.type === 'search'
      ? { ...history.value, searches: history.value.searches.filter(search => search.id !== row.id) }
      : { ...history.value, items: history.value.items.filter(item => item.id !== row.id) }
    const total = visibleItems.value.length
    selectedIndex.value = Math.max(0, Math.min(index, total - 1))
    if (!remembers(selectedIndex.value)) activeCell.value = 'item'
    announcement.value = { kind: 'removed', title: row.title }
    try {
      await invoke('search_history_delete', { id: row.id })
    } catch {
      // Show what is really stored.
      if (token === activeQueryToken) await loadHistory()
    }
  }

  /** Forget everything at once, keeping the removed rows for Undo for a few seconds. */
  async function clearAll() {
    if (query.value.trim()) return
    const token = activeQueryToken
    const commands = usedCommands.value
    usedCommands.value = []
    history.value = { searches: [], items: [] }
    selectedIndex.value = 0
    activeCell.value = 'item'
    dropUndo()
    announcement.value = { kind: 'cleared' }
    try {
      const removed = await invoke<SearchHistory>('search_history_clear')
      if (token !== activeQueryToken || !isOpen.value) return
      if (!removed.searches.length && !removed.items.length) return
      cleared.value = { history: removed, commands }
      undoTimer = setTimeout(dropUndo, UNDO_WINDOW_MS)
    } catch {
      if (token === activeQueryToken) await loadHistory()
    }
  }

  /** Put back exactly what the last Clear all removed, while Undo is offered. */
  async function undo() {
    const rows = cleared.value
    if (!rows) return
    dropUndo()
    announcement.value = null
    usedCommands.value = rows.commands
    try {
      await invoke('search_history_restore', { history: rows.history })
    } catch { /* The list below shows what is stored. */ }
    if (isOpen.value && !query.value.trim()) await loadHistory()
  }

  /** Places that need no search: pages, and the lessons of the learner's courses. */
  function nearby(): OmniSearchResult[] {
    const covers = new Map(library.value.courses.map(course => [course.id, course]))
    return [...pages.value, ...library.value.lessons.map<OmniSearchResult>(lesson => ({
      id: `lesson:${lesson.id}`,
      type: 'lesson',
      title: lesson.title,
      subtitle: lesson.course_title,
      cover: covers.get(lesson.course_id),
      route: learnRoute(lesson.course_id, lesson.id),
    }))]
  }

  /** A remembered place as it is now; nothing when it is a page this device no longer has. */
  function reopen(row: OpenedItem): OmniSearchResult[] {
    if (row.kind === 'page') return pages.value.filter(page => page.id === row.id)
    const course = row.kind === 'course' ? library.value.courses.find(one => `course:${one.id}` === row.id) : undefined
    return [{
      type: row.kind, id: row.id, title: row.title, subtitle: row.subtitle ?? undefined,
      icon: row.icon ?? undefined, route: row.route, cover: course,
    }]
  }

  /** `interaction` is the learner's last move of the highlight before this text was typed. */
  async function runQuery(q: string, interaction: number) {
    const token = ++activeQueryToken
    const generation = profileGeneration
    const current = () => token === activeQueryToken && generation === profileGeneration
    const local = nearby()
    // Once the learner has moved the highlight the rows hold their places, and later finds go below them.
    const publish = (found: OmniSearchResult[]) => {
      const best = bestMatches(q, found, local)
      if (interaction === interactionToken) {
        results.value = best
        return
      }
      const shown = new Set(results.value.map(item => item.route))
      results.value = limitByDomain([...results.value, ...best.filter(item => !shown.has(item.route))], PER_DOMAIN_LIMIT)
    }
    try {
      const substringRequest = Promise.all([
        invoke<SkillInfo[]>('list_skills', { search: q }).catch(() => []),
        invoke<Course[]>('list_courses').catch(() => []),
        offline.value ? [] : invoke<CatalogEntry[]>('search_catalog', { query: q, limit: CANDIDATE_LIMIT }).catch(() => []),
        invoke<Classroom[]>('classroom_list').catch(() => []),
        invoke<NotesPage>('notes_page', { req: { filter: { kind: 'all' }, order: 'recent', query: q, cursor: null } })
          .then(page => page.notes.map<OmniSearchResult>(note => ({
            id: `note:${note.id}`,
            type: 'note',
            title: note.heading,
            subtitle: note.course_title ?? t('notes.inbox'),
            route: `/learning/notebook?note=${note.id}`,
          }))).catch(() => []),
        invoke<PublicProfile[]>('search_people', { query: q, limit: PER_DOMAIN_LIMIT })
          .then(people => people.flatMap(personToResult)).catch(() => []),
      ])

      const keywordRequest = invoke<KeywordHit[]>('keyword_search', { query: q }).catch(() => [])
      const [skills, courses, catalog, classrooms, notes, people] = await substringRequest
      if (!current()) return

      const lower = q.toLowerCase()
      const substrings: OmniSearchResult[] = [
        ...skills.slice(0, CANDIDATE_LIMIT).map(skillToResult),
        ...courses
          .filter(c => matchesCourse(c, lower))
          .slice(0, CANDIDATE_LIMIT)
          .map(courseToResult),
        ...catalog.slice(0, CANDIDATE_LIMIT).map(catalogToResult),
        ...classrooms
          .filter(c => matchesClassroom(c, lower))
          .slice(0, CANDIDATE_LIMIT)
          .map(classroomToResult),
      ]
      const personal = [...notes, ...people]

      // Publish these as soon as they arrive, even if the index is unavailable.
      publish([...substrings, ...personal])
      loading.value = false
      const hits = (await keywordRequest).filter(hit => !offline.value || hit.kind !== 'catalog')
      if (!current()) return

      const keywords = localResults(hits, substrings, courses, classrooms)
      const seenRoutes = new Set<string>()
      const merged = keywords.length ? [...keywords, ...substrings].filter(item => {
        if (seenRoutes.has(item.route)) return false
        seenRoutes.add(item.route)
        return true
      }) : substrings
      let candidates = limitByDomain(merged, CANDIDATE_LIMIT)
      if (keywords.length) publish([...candidates, ...personal])
      if (await meaningPreviewEnabled()) {
        if (!current()) return
        const meaning = await invoke<MeaningResults>('meaning_search', {
          query: q,
          substrings: substrings.map(item => ({
            kind: item.type, id: item.id.slice(item.type.length + 1), title: item.title,
          })),
        }).catch(() => null)
        if (!current()) return
        if (meaning?.used_meaning) {
          candidates = limitByDomain(localResults(meaning.hits, substrings, courses, classrooms), CANDIDATE_LIMIT)
          if (interaction === interactionToken) correctedQuery.value = meaning.corrected_query
          publish([...candidates, ...personal])
        }
      }
      if (!current()) return
      // The optional check never sees a search that found the learner's own notes or a person.
      if (personal.length) return
      void invoke<Record<string, DecisionJudgment>>('decision_search', {
        query: q, candidates: candidates.map(item => ({ id: item.id, title: item.title, description: item.subtitle ?? '' })),
      }).then(ranks => {
        if (!current() || interaction !== interactionToken || query.value.trim() !== q || !Object.keys(ranks).length) return
        const score = (item: OmniSearchResult) => ranks[item.id]?.probabilities.relevant ?? 0
        const judged = limitByDomain([...candidates].sort((a, b) => score(b) - score(a)), PER_DOMAIN_LIMIT)
        // Pages and lessons keep the places their titles earned.
        const ordered = results.value.flatMap(item => isSearched(item) ? judged.shift() ?? [] : item)
        results.value = [...ordered, ...judged]
      }).catch(() => { /* Keep local results when disabled, uncertain, or unavailable. */ })
    } finally {
      if (current()) loading.value = false
    }
  }

  return {
    isOpen: readonly(isOpen),
    mode: readonly(mode),
    step,
    offline,
    blocked: readonly(blocked),
    resumable,
    /** Shuts the palette, and keeps it shut, while an assessment or interview is open. */
    setBlocked(value: boolean) {
      blocked.value = value
      if (value && isOpen.value) close()
    },
    show,
    back,
    remembers,
    query: readonly(query),
    results,
    loading: readonly(loading),
    selectedIndex: readonly(selectedIndex),
    correctedQuery: readonly(correctedQuery),
    packOffer,
    installOfferedPack,
    dismissPackOffer,
    visibleItems,
    groupedItems,
    activeCell: readonly(activeCell),
    announcement: readonly(announcement),
    undoAvailable: computed(() => cleared.value !== null),
    highlight(index: number, cell: HistoryCell = 'item') {
      selectedIndex.value = index
      activeCell.value = cell
      interactionToken += 1
    },
    /** Move between the highlighted row's text and its remove button. */
    setCell(cell: HistoryCell) {
      if (cell === 'item' || remembers(selectedIndex.value)) activeCell.value = cell
    },
    open,
    close,
    setQuery,
    navigate,
    select,
    selectAt,
    remove,
    clearAll,
    undo,
  }
}

/** What choosing a row leads to: a route, something to run once the palette has closed, or nothing yet. */
export type PaletteOutcome = string | (() => unknown) | null

const NOTE_SYMBOL = 'M6 4h9l4 4v12H6zM9 11h7M9 15h5'

const learnRoute = (courseId: string, elementId?: string | null) =>
  `/learn/${courseId}${elementId ? `?element=${elementId}` : ''}`

/** Rows whose title, or other words for it, hold the text, best first. */
function byTitle<Row extends PaletteRow>(q: string, rows: readonly Row[]): Row[] {
  return rows
    .flatMap(row => {
      const score = matchTitle(q, row.title, row.words)
      return score === null ? [] : [{ row, score }]
    })
    .sort((a, b) => a.score - b.score)
    .map(({ row }) => row)
}

/**
 * One list of everything found. A title that holds the text leads; what a
 * search found some other way follows in the order it ranked it.
 */
function bestMatches(q: string, found: readonly OmniSearchResult[], local: readonly OmniSearchResult[]): OmniSearchResult[] {
  const scored = [
    ...local.flatMap(item => {
      const score = matchTitle(q, item.title, item.words)
      return score === null ? [] : [{ item, score }]
    }),
    ...found.map(item => ({ item, score: Math.min(matchTitle(q, item.title) ?? FOUND_ELSEWHERE, FOUND_ELSEWHERE) })),
  ].sort((a, b) => a.score - b.score)
  const routes = new Set<string>()
  return limitByDomain(scored.flatMap(({ item }) => {
    if (routes.has(item.route)) return []
    routes.add(item.route)
    return item
  }), PER_DOMAIN_LIMIT)
}

function limitByDomain(items: OmniSearchResult[], limit: number): OmniSearchResult[] {
  const counts = new Map<OmniSearchResult['type'], number>()
  return items.filter(item => {
    const n = counts.get(item.type) ?? 0
    if (n >= limit) return false
    counts.set(item.type, n + 1)
    return true
  })
}

function localResults(
  hits: LocalHit[], substrings: OmniSearchResult[], courses: Course[], classrooms: Classroom[],
): OmniSearchResult[] {
  const byId = new Map(substrings.map(item => [item.id, item]))
  const byCourse = new Map(courses.map(course => [course.id, course]))
  const byClassroom = new Map(classrooms.map(room => [room.id, room]))
  const items: OmniSearchResult[] = []
  for (const hit of hits) {
    const id = hit.kind + ':' + hit.id
    let item = byId.get(id)
    if (!item) {
      if (hit.kind === 'skill' || hit.kind === 'catalog') {
        const path = hit.kind === 'skill' ? '/skills/' : '/courses/'
        item = { id, type: hit.kind, title: hit.title, route: path + hit.id }
      } else if (hit.kind === 'course') {
        const course = byCourse.get(hit.id)
        if (course) item = courseToResult(course)
      } else {
        const room = byClassroom.get(hit.id)
        if (room) item = classroomToResult(room)
      }
    }
    if (item) items.push(hit.layer === 'meaning' ? { ...item, meaning: true } : item)
  }
  return items
}

// ── Mappers ────────────────────────────────────────────────────────

function pageToResult(page: NavDestination): OmniSearchResult {
  const { t } = i18n.global
  return {
    id: `page:${page.id}`,
    type: 'page',
    ...named(page.labelKey),
    subtitle: page.workspace === 'core' ? undefined : t(WORKSPACES[page.workspace].nameKey),
    symbol: page.icon,
    route: page.path,
  }
}

function personToResult(person: PublicProfile): OmniSearchResult[] {
  const title = person.display_name || person.username
  if (!title) return []
  return [{
    id: `person:${person.did}`,
    type: 'person',
    title,
    subtitle: person.username ? `@${person.username}` : undefined,
    route: `/u/${person.did}`,
  }]
}

function skillToResult(s: SkillInfo): OmniSearchResult {
  const parts: string[] = []
  if (s.bloom_level) parts.push(capitalize(s.bloom_level))
  if (s.subject_name) parts.push(s.subject_name)
  return {
    id: `skill:${s.id}`,
    type: 'skill',
    title: s.name,
    subtitle: parts.join(' · ') || undefined,
    route: `/skills/${s.id}`,
  }
}

function courseToResult(c: Course): OmniSearchResult {
  return {
    id: `course:${c.id}`,
    type: 'course',
    title: c.title,
    cover: c,
    subtitle: courseTeamNames(c).join(', ') || c.description || undefined,
    person_did: (personName(courseLead(c)) && courseLead(c).did) || undefined,
    route: `/courses/${c.id}`,
  }
}

function catalogToResult(c: CatalogEntry): OmniSearchResult {
  return {
    id: `catalog:${c.course_id}`,
    type: 'catalog',
    title: c.title,
    subtitle: courseTeamNames(c).join(', ') || c.description || undefined,
    person_did: (personName(courseLead(c)) && courseLead(c).did) || undefined,
    route: `/courses/${c.course_id}`,
  }
}

function classroomToResult(c: Classroom): OmniSearchResult {
  return {
    id: `classroom:${c.id}`,
    type: 'classroom',
    title: c.name,
    subtitle: c.description || undefined,
    icon: c.icon_emoji || undefined,
    route: `/classrooms/${c.id}`,
  }
}

// ── Client-side filters (for domains without backend search) ───────

function matchesCourse(c: Course, lower: string): boolean {
  if (c.title.toLowerCase().includes(lower)) return true
  if (c.description?.toLowerCase().includes(lower)) return true
  if (courseTeamNames(c).some(name => name.toLowerCase().includes(lower))) return true
  if (c.tags?.some(t => t.toLowerCase().includes(lower))) return true
  return false
}

function matchesClassroom(c: Classroom, lower: string): boolean {
  if (c.name.toLowerCase().includes(lower)) return true
  if (c.description?.toLowerCase().includes(lower)) return true
  return false
}

onProfileLocked(() => {
  closePalettePack()
  mode.value = 'go'
  step.value = null
  usedCommands.value = []
  blocked.value = false
  library.value = { courses: [], enrollments: [], lessons: [] }
  correctedQuery.value = null
  profileGeneration += 1
  activeQueryToken += 1
  if (debounceTimer) clearTimeout(debounceTimer)
  debounceTimer = null
  isOpen.value = false
  query.value = ''
  results.value = []
  loading.value = false
  selectedIndex.value = 0
  history.value = { searches: [], items: [] }
  activeCell.value = 'item'
  announcement.value = null
  dropUndo()
  pendingRecord = undefined
})

// ── Utils ──────────────────────────────────────────────────────────

function capitalize(s: string): string {
  return s.length === 0 ? s : s.charAt(0).toUpperCase() + s.slice(1)
}
