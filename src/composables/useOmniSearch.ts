import { ref, computed, readonly } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import type { Course, CatalogEntry, SkillInfo, Classroom, DecisionJudgment } from '@/types'

/**
 * A single result surfaced by the omni search palette.
 */
export interface OmniSearchResult {
  id: string
  type: 'skill' | 'course' | 'catalog' | 'classroom'
  title: string
  subtitle?: string
  icon?: string
  route: string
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

interface RecentSearchRow {
  type: 'search'
  id: string
  title: string
  subtitle?: undefined
  icon?: undefined
}

type PaletteRow = RecentSearchRow | OmniSearchResult

interface SearchHistory {
  searches: { id: string; query: string; surface: string; used_at: number }[]
  items: {
    id: string
    kind: OmniSearchResult['type']
    title: string
    subtitle: string | null
    icon: string | null
    route: string
    used_at: number
  }[]
}

// Discard the old, unencrypted cache left by earlier builds.
try { window.localStorage.removeItem('alexandria:omni-search-recents') } catch { /* Storage may be disabled. */ }

// ── Singleton state ────────────────────────────────────────────────

const isOpen = ref(false)
const query = ref('')
const results = ref<OmniSearchResult[]>([])
const loading = ref(false)
const selectedIndex = ref(0)
const history = ref<SearchHistory>({ searches: [], items: [] })
const coarsePointer = ref(false)
let pendingRecord: Promise<unknown> | undefined

let debounceTimer: ReturnType<typeof setTimeout> | null = null
let interactionToken = 0
let activeQueryToken = 0
let profileGeneration = 0

// ── Public composable ──────────────────────────────────────────────

export function useOmniSearch() {
  const { invoke } = useLocalApi()

  const groupedItems = computed(() => {
    if (query.value.trim()) {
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
    isOpen.value = true
    selectedIndex.value = 0
    coarsePointer.value = window.matchMedia?.('(pointer: coarse)').matches ?? false
    if (!query.value.trim()) void loadHistory()
  }

  function close() {
    activeQueryToken += 1
    isOpen.value = false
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
    activeQueryToken += 1
    query.value = q
    results.value = []
    history.value = { searches: [], items: [] }
    selectedIndex.value = 0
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
    const { type: kind, ...opened } = item
    pendingRecord = invoke('search_history_record', {
      query: query.value.trim() || null, item: { ...opened, kind },
    }).catch(() => { /* Navigation still works when history is unavailable. */ })
    close()
    return item.route
  }

  async function runQuery(q: string) {
    const token = ++activeQueryToken
    const generation = profileGeneration
    loading.value = true
    try {
      const [skills, courses, catalog, classrooms] = await Promise.all([
        invoke<SkillInfo[]>('list_skills', { search: q }).catch(() => []),
        invoke<Course[]>('list_courses').catch(() => []),
        invoke<CatalogEntry[]>('search_catalog', { query: q, limit: CANDIDATE_LIMIT }).catch(() => []),
        invoke<Classroom[]>('classroom_list').catch(() => []),
      ])

      if (token !== activeQueryToken || generation !== profileGeneration) return

      const lower = q.toLowerCase()
      const merged: OmniSearchResult[] = [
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

      const limit = (items: OmniSearchResult[]) => GROUP_ORDER.flatMap(type => items.filter(item => item.type === type).slice(0, PER_DOMAIN_LIMIT))
      results.value = limit(merged)
      selectedIndex.value = 0
      const interaction = interactionToken
      // Local results stay usable while the optional provider runs. A keyboard
      // interaction freezes their order for this query.
      void invoke<Record<string, DecisionJudgment>>('decision_search', {
        query: q, candidates: merged.map(item => ({ id: item.id, title: item.title, description: item.subtitle ?? '' })),
      }).then(ranks => {
        if (token !== activeQueryToken || generation !== profileGeneration || interaction !== interactionToken || query.value.trim() !== q) return
        const score = (item: OmniSearchResult) => ranks[item.id]?.probabilities.relevant ?? 0
        if (Object.keys(ranks).length) results.value = limit([...merged].sort((a, b) => score(b) - score(a)))
      }).catch(() => { /* Keep local results when disabled, uncertain, or unavailable. */ })
    } finally {
      if (token === activeQueryToken && generation === profileGeneration) loading.value = false
    }
  }

  return {
    isOpen: readonly(isOpen),
    query: readonly(query),
    results: readonly(results),
    loading: readonly(loading),
    selectedIndex: readonly(selectedIndex),
    visibleItems,
    groupedItems,
    highlight(index: number) {
      selectedIndex.value = index
      interactionToken += 1
    },
    open,
    close,
    setQuery,
    navigate,
    select,
    selectAt,
  }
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
    subtitle: c.author_name || c.description || undefined,
    route: `/courses/${c.id}`,
  }
}

function catalogToResult(c: CatalogEntry): OmniSearchResult {
  return {
    id: `catalog:${c.course_id}`,
    type: 'catalog',
    title: c.title,
    subtitle: c.description || undefined,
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
  if (c.author_name?.toLowerCase().includes(lower)) return true
  if (c.tags?.some(t => t.toLowerCase().includes(lower))) return true
  return false
}

function matchesClassroom(c: Classroom, lower: string): boolean {
  if (c.name.toLowerCase().includes(lower)) return true
  if (c.description?.toLowerCase().includes(lower)) return true
  return false
}

onProfileLocked(() => {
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
  pendingRecord = undefined
})

// ── Utils ──────────────────────────────────────────────────────────

function capitalize(s: string): string {
  return s.length === 0 ? s : s.charAt(0).toUpperCase() + s.slice(1)
}
