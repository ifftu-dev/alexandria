import { nextTick, onScopeDispose } from 'vue'
import { useRouter } from 'vue-router'
import { cancelMotion } from './useMotion'

/** A restore that never reaches a route (a blocked or same-page step) ends by itself. */
const LIMIT_MS = 1000

/**
 * Going back or forward in history shows the page as it was, in place. iOS has
 * already played its own swipe over a picture of that page, so anything the live
 * page animates afterwards reads as a flash. From the `popstate` until the
 * restored page has been drawn, `data-history-restore` on `:root` holds every
 * transition (main.css) and `animateMotion` does nothing. Ordinary navigation
 * keeps its motion.
 */
export function useHistoryRestore(): void {
  const router = useRouter()
  const root = document.documentElement
  let restore = 0
  let limit: ReturnType<typeof setTimeout> | undefined

  function end(): void {
    restore += 1
    clearTimeout(limit)
    delete root.dataset.historyRestore
  }
  function begin(): void {
    end()
    cancelMotion()
    root.dataset.historyRestore = ''
    limit = setTimeout(end, LIMIT_MS)
  }
  // Before the router's own listener acts, and before any style is worked out.
  window.addEventListener('popstate', begin, true)
  const stop = router.afterEach(() => {
    if (root.dataset.historyRestore === undefined) return
    const current = restore
    // Two frames: the new state has then been drawn without a transition.
    void nextTick(() => requestAnimationFrame(() => requestAnimationFrame(() => { if (current === restore) end() })))
  })
  onScopeDispose(() => {
    window.removeEventListener('popstate', begin, true)
    stop()
    end()
  })
}
