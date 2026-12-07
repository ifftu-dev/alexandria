import type { SettingEntry } from '@/composables/useSettings'
import type { OpenedItem, SearchHistory } from '@/types'

interface Backend { invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown> }

const empty = (): SearchHistory => ({ searches: [], items: [] })

/**
 * Search history over another fixture backend: the device-scoped
 * `search.remember_recent` switch and the store it guards, with the backend's
 * rules (turning the switch off clears the store; while it is off, list
 * returns nothing). `stored` seeds three searches and one opened item, or
 * nothing. Calls to the search history commands are recorded.
 */
export function withSearchHistory(base: Backend, stored: 'some' | 'none') {
  let enabled = true
  let history: SearchHistory = stored === 'none' ? empty() : {
    searches: ['merge sort', 'graph search', 'recursion'].map((query, index) => ({
      id: `search-${index + 1}`, surface: 'omni', query, used_at: 1_764_900_000_000 - index * 60_000 })),
    items: [{ id: 'course:course-sorting', kind: 'course', title: 'Sorting algorithms', subtitle: null, icon: null,
      route: '/courses/course-sorting', used_at: 1_764_900_000_000 }],
  }
  const calls: string[] = []
  const setting = (): SettingEntry => ({ key: 'search.remember_recent', scope: 'device', category: 'Privacy',
    label: 'Remember recent searches', description: '', kind: 'bool', default_value: 'true',
    current_value: String(enabled), is_default: enabled })

  async function invoke(command: string, args?: Record<string, unknown>): Promise<unknown> {
    if (command.startsWith('search_history_')) calls.push(command)
    switch (command) {
      case 'list_settings': return [...await base.invoke(command, args) as SettingEntry[], setting()]
      case 'set_setting':
        if (args?.key !== 'search.remember_recent') return base.invoke(command, args)
        enabled = args.value === 'true'
        if (!enabled) history = empty()
        return null
      case 'search_history_list': return enabled ? structuredClone(history) : empty()
      case 'search_history_record': {
        if (!enabled) return null
        const item = args?.item as OpenedItem
        const query = args?.query
        const used_at = Date.now()
        if (typeof query === 'string') {
          history.searches = [{ id: 'query:' + query, query, surface: 'omni', used_at }, ...history.searches.filter(row => row.query !== query)]
        }
        history.items = [{ ...item, used_at }, ...history.items.filter(row => row.id !== item.id)]
        return null
      }
      case 'search_history_delete':
        history.searches = history.searches.filter(row => row.id !== args?.id)
        history.items = history.items.filter(row => row.id !== args?.id)
        return null
      case 'search_history_restore':
        if (enabled) history = structuredClone(args?.history as SearchHistory)
        return null
      case 'search_history_clear': {
        const removed = history
        history = empty()
        return removed
      }
      case 'tutoring_status': return null
    }
    return base.invoke(command, args)
  }
  return { invoke, calls, get store() { return history }, list: () => invoke('search_history_list') as Promise<SearchHistory> }
}
