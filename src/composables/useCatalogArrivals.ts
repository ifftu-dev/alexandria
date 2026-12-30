import { onMounted, onBeforeUnmount } from 'vue'
import { listen } from '@tauri-apps/api/event'
import { getProfileSessionToken } from './profileSession'
import { useLocalApi } from './useLocalApi'
import type { Course } from '@/types'

export function useCatalogArrivals(update: (courses: Course[]) => void) {
  const { invoke } = useLocalApi()
  const queue = new Map<string, string>()
  let disposed = false
  let running = false
  let unlisten: (() => void) | undefined

  async function drain() {
    if (running) return
    running = true
    try {
      while (!disposed && queue.size) {
        const [courseId, session] = queue.entries().next().value!
        queue.delete(courseId)
        if (session !== getProfileSessionToken()) continue
        try {
          const added = await invoke<number>('hydrate_catalog_courses', { courseId, limit: 1 })
          if (!added || disposed || session !== getProfileSessionToken()) continue
          const courses = await invoke<Course[]>('list_courses')
          if (!disposed && session === getProfileSessionToken()) update(courses)
        } catch {
          // A later visit retries entries that didn't resolve on arrival.
        }
      }
    } finally {
      running = false
    }
  }

  onMounted(() => {
    if (!('__TAURI_INTERNALS__' in window)) return
    void listen<[string, string]>('catalog-arrived', ({ payload: [session, id] }) => {
      if (disposed || session !== getProfileSessionToken() || queue.size >= 64) return
      queue.set(id, session)
      void drain()
    }).then(stop => { if (disposed) stop(); else unlisten = stop })
      .catch(() => console.warn('Catalog updates unavailable'))
  })
  onBeforeUnmount(() => {
    disposed = true
    queue.clear()
    unlisten?.()
  })
}
