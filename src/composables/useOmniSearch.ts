import { ref, shallowRef, computed, readonly } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import {
  closePalettePack, dismissPackOffer, installOfferedPack, meaningPreviewEnabled,
  openPalettePack, packOffer,
} from './paletteSearchPack'
import { courseLead, courseTeamNames, personName } from '@/utils/byline'
import type { Course, CatalogEntry, SkillInfo, Classroom, DecisionJudgment, OpenedItem, SearchHistory } from '@/types'

/**
 * A single result surfaced by the omni search palette.
 */
export interface OmniSearchResult {
  id: string
  type: OpenedItem['kind']
  title: string
  subtitle?: string
  /** The person the subtitle names first, whose online dot leads it. */
  person_did?: string
  meaning?: true
  icon?: string
  route: string
}

interface KeywordHit {
  kind: OmniSearchResult['type']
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

const GROUP_ORDER: OmniSearchResult['type'][] = [
  'skill',
  'course',
  'catalog',
  'classroom',
]

const PER_DOMAIN_LIMIT = 5
const CANDIDATE_LIMIT = 20
const DEBOUNCE_MS = 150
/** How long Clear all keeps the cleared rows in memory for Undo. */
const UNDO_WINDOW_MS = 6000

interface RecentSearchRow {
  type: 'search'
  id: string
  title: string
  route?: undefined
  subtitle?: undefined
  person_did?: undefined
  icon?: undefined
  meaning?: undefined
}

export type PaletteRow = RecentSearchRow | OmniSearchResult
export type HistoryCell = 'item' | 'remove'

/** What the palette last did to the history, for its status region. */
export type OmniAnnouncement = { kind: 'removed'; title: string } | { kind: 'cleared' }

// Discard the old, unencrypted cache left by earlier builds.
try { window.localStorage.removeItem('alexandria:omni-search-recents') } catch { /* Storage may be disabled. */ }

// ── Singleton state ────────────────────────────────────────────────

const isOpen = ref(false)
const query = ref('')
const results = ref<OmniSearchResult[]>([])
const correctedQuery = ref<string | null>(null)
const ranked = ref(false)
const loading = ref(false)
const selectedIndex = ref(0)
const history = ref<SearchHistory>({ searches: [], items: [] })
const coarsePointer = ref(false)
/** The highlighted row's cell: its text, or its remove button. */
const activeCell = ref<HistoryCell>('item')
const announcement = ref<OmniAnnouncement | null>(null)
/** The rows Clear all removed, held in memory only while Undo is offered, exactly as the backend returned them. */
const cleared = shallowRef<SearchHistory | null>(null)
let undoTimer: ReturnType<typeof setTimeout> | null = null
let pendingRecord: Promise<unknown> | undefined

let debounceTimer: ReturnType<typeof setTimeout> | null = null
let interactionToken = 0
let activeQueryToken = 0
let profileGeneration = 0

function dropUndo() {
  if (undoTimer) clearTimeout(undoTimer)
  undoTimer = null
  cleared.value = null
}

// ── Public composable ──────────────────────────────────────────────

export function useOmniSearch() {
  const { invoke } = useLocalApi()

  const groupedItems = computed(() => {
    if (query.value.trim()) {
      if (ranked.value) return [{ type: 'ranked' as const, items: results.value }]
      return GROUP_ORDER.map(type => ({ type, items: results.value.filter(item => item.type === type) }))
        .filter(group => group.items.length)
    }
    const searches: RecentSearchRow[] = history.value.searches.slice(0, coarsePointer.value ? 5 : 8)
      .map(row => ({ type: 'search', id: row.id, title: row.query }))
    const items: OmniSearchResult[] = history.value.items.slice(0, 3).map(row => ({
      type: row.kind, id: row.id, title: row.title, subtitle: row.subtitle ?? undefined,
      icon: row.icon ?? undefined, route: row.route,
    }))
    return [{ type: 'recentSearches' as const, items: searches }, { type: 'jumpBackIn' as const, items }]
      .filter(group => group.items.length)
  })
  const visibleItems = computed(() => groupedItems.value.flatMap<PaletteRow>(group => group.items))

  async function loadHistory() {
    const token = activeQueryToken
    try {
      if (pendingRecord) await pendingRecord
      if (token !== activeQueryToken) return
      const rows = await invoke<SearchHistory>('search_history_list')
      if (token === activeQueryToken) history.value = rows
    } catch { /* A locked profile has no visible history. */ }
  }

  function open() {
    if (isOpen.value) return
    openPalettePack()
    isOpen.value = true
    selectedIndex.value = 0
    coarsePointer.value = window.matchMedia?.('(pointer: coarse)').matches ?? false
    if (!query.value.trim()) void loadHistory()
  }

  function close() {
    closePalettePack()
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
    correctedQuery.value = null
    activeQueryToken += 1
    query.value = q
    results.value = []
    history.value = { searches: [], items: [] }
    selectedIndex.value = 0
    activeCell.value = 'item'
    if (debounceTimer) clearTimeout(debounceTimer)
    const trimmed = q.trim()
    if (!trimmed) {
      if (isOpen.value) void loadHistory()
      loading.value = false
      return
    }
    debounceTimer = setTimeout(() => {
      void runQuery(trimmed)
    }, DEBOUNCE_MS)
  }

  /** Move the selected index by +1 or -1 with wrap-around. */
  function navigate(direction: 1 | -1) {
    interactionToken += 1
    const total = visibleItems.value.length
    if (total === 0) return
    const next = (selectedIndex.value + direction + total) % total
    selectedIndex.value = next
  }

  /** Select the currently highlighted item — returns the route or null. */
  function select(): string | null {
    return selectAt(selectedIndex.value)
  }

  /** Directly select a result by index (used on click). */
  function selectAt(index: number): string | null {
    const item = visibleItems.value[index]
    if (!item) return null
    if (item.type === 'search') {
      setQuery(item.title)
      return null
    }
    const { type: kind, id, title, route, subtitle, icon } = item
    pendingRecord = invoke('search_history_record', {
      query: query.value.trim() || null, item: { id, kind, title, route, subtitle, icon },
    }).catch(() => { /* Navigation still works when history is unavailable. */ })
    close()
    return item.route
  }

  /**
   * Forget one remembered row (the highlighted one by default). The next
   * kept row fills its group, and the highlight stays on the row that took
   * its place, or moves to the previous one at the end. No Undo.
   */
  async function remove(index = selectedIndex.value) {
    if (query.value.trim()) return
    const row = visibleItems.value[index]
    if (!row) return
    const token = activeQueryToken
    history.value = row.type === 'search'
      ? { ...history.value, searches: history.value.searches.filter(search => search.id !== row.id) }
      : { ...history.value, items: history.value.items.filter(item => item.id !== row.id) }
    const total = visibleItems.value.length
    selectedIndex.value = Math.max(0, Math.min(index, total - 1))
    if (!total) activeCell.value = 'item'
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
    history.value = { searches: [], items: [] }
    selectedIndex.value = 0
    activeCell.value = 'item'
    dropUndo()
    announcement.value = { kind: 'cleared' }
    try {
      const removed = await invoke<SearchHistory>('search_history_clear')
      if (token !== activeQueryToken || !isOpen.value) return
      if (!removed.searches.length && !removed.items.length) return
      cleared.value = removed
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
    try {
      await invoke('search_history_restore', { history: rows })
    } catch { /* The list below shows what is stored. */ }
    if (isOpen.value && !query.value.trim()) await loadHistory()
  }

  async function runQuery(q: string) {
    const token = ++activeQueryToken
    const generation = profileGeneration
    const current = () => token === activeQueryToken && generation === profileGeneration
    loading.value = true
    try {
      const substringRequest = Promise.all([
        invoke<SkillInfo[]>('list_skills', { search: q }).catch(() => []),
        invoke<Course[]>('list_courses').catch(() => []),
        invoke<CatalogEntry[]>('search_catalog', { query: q, limit: CANDIDATE_LIMIT }).catch(() => []),
        invoke<Classroom[]>('classroom_list').catch(() => []),
      ])

      const keywordRequest = invoke<KeywordHit[]>('keyword_search', { query: q }).catch(() => [])
      const [skills, courses, catalog, classrooms] = await substringRequest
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

      // Publish the existing search as soon as it finishes, even if the index is unavailable.
      ranked.value = false
      results.value = limitByDomain(substrings, PER_DOMAIN_LIMIT)
      selectedIndex.value = 0
      loading.value = false
      const interaction = interactionToken
      const hits = await keywordRequest
      if (!current()) return

      const keywords = localResults(hits, substrings, courses, classrooms)
      const seenRoutes = new Set<string>()
      const merged = keywords.length ? [...keywords, ...substrings].filter(item => {
        if (seenRoutes.has(item.route)) return false
        seenRoutes.add(item.route)
        return true
      }) : substrings
      let candidates = limitByDomain(merged, CANDIDATE_LIMIT)
      if (interaction === interactionToken && keywords.length) {
        ranked.value = true
        results.value = limitByDomain(candidates, PER_DOMAIN_LIMIT)
      }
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
          if (interaction === interactionToken) {
            ranked.value = true
            results.value = limitByDomain(candidates, PER_DOMAIN_LIMIT)
            correctedQuery.value = meaning.corrected_query
          }
        }
      }
      if (!current()) return
      // Keep the existing optional check separate. Keyboard navigation freezes the visible order.
      void invoke<Record<string, DecisionJudgment>>('decision_search', {
        query: q, candidates: candidates.map(item => ({ id: item.id, title: item.title, description: item.subtitle ?? '' })),
      }).then(ranks => {
        if (!current() || interaction !== interactionToken || query.value.trim() !== q || !Object.keys(ranks).length) return
        const score = (item: OmniSearchResult) => ranks[item.id]?.probabilities.relevant ?? 0
        const rescored = [...candidates].sort((a, b) => score(b) - score(a))
        const ordered = ranked.value ? rescored : GROUP_ORDER.flatMap(type => rescored.filter(item => item.type === type))
        results.value = limitByDomain(ordered, PER_DOMAIN_LIMIT)
      }).catch(() => { /* Keep local results when disabled, uncertain, or unavailable. */ })
    } finally {
      if (current()) loading.value = false
    }
  }

  return {
    isOpen: readonly(isOpen),
    query: readonly(query),
    results: readonly(results),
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
      if (!query.value.trim() && visibleItems.value.length) activeCell.value = cell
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
