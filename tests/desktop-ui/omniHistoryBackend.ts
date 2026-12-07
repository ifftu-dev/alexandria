import type { SearchHistory } from '@/types'

/**
 * The search palette's history commands over an in-memory store, with the
 * rules the palette relies on: delete by identifier, clear returning what it
 * removed, restore putting exactly that back. Search commands answer one skill.
 */
const QUERIES = ['graph theory', 'binary search', 'cybersecurity basics', 'الگورتھم کی بنیادیں']

export function omniHistoryBackend() {
  const store: SearchHistory = {
    searches: QUERIES.map((query, i) => ({ id: `search-${i}`, surface: 'omni', query, used_at: 1_000 - i })),
    items: [
      { id: 'skill:sorting', kind: 'skill', title: 'Sorting algorithms', subtitle: 'Apply · Algorithms', icon: null, route: '/skills/sorting', used_at: 900 },
      { id: 'course:graphs', kind: 'course', title: 'Graphs 101', subtitle: 'Dr. Vasquez', icon: null, route: '/courses/graphs', used_at: 899 },
    ],
  }
  const calls: { command: string; args: unknown }[] = []

  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    calls.push({ command, args: args ? structuredClone(args) : undefined })
    switch (command) {
      case 'search_history_list': return structuredClone(store)
      case 'search_history_record': return null
      case 'search_history_delete':
        store.searches = store.searches.filter(row => row.id !== args?.id)
        store.items = store.items.filter(row => row.id !== args?.id)
        return null
      case 'search_history_clear': {
        const removed = structuredClone(store)
        store.searches = []
        store.items = []
        return removed
      }
      case 'search_history_restore': {
        const history = args?.history as SearchHistory
        store.searches = history.searches
        store.items = history.items
        return null
      }
      case 'list_skills': return [{ id: 'sorting', name: 'Sorting algorithms', bloom_level: 'apply', subject_name: 'Algorithms' }]
      case 'list_courses': case 'search_catalog': case 'classroom_list': return []
      case 'decision_search': return {}
      default: throw new Error(`Unexpected fixture IPC command: ${command}`)
    }
  }

  return { invoke, store, calls }
}
