import { onMounted, onUnmounted } from 'vue'

// Refresh the local recipient inbox while the view is open. Network delivery
// belongs to the backend and continues independently of these reads.
export function useGuardianNotebookRefresh(read: () => Promise<void>) {
  let timer: ReturnType<typeof setInterval> | undefined
  let reading = false
  async function refresh() {
    if (reading || document.visibilityState === 'hidden') return
    reading = true
    try { await read() } finally { reading = false }
  }
  onMounted(() => {
    void refresh()
    timer = setInterval(refresh, 15000)
    document.addEventListener('visibilitychange', refresh)
    window.addEventListener('focus', refresh)
  })
  onUnmounted(() => {
    clearInterval(timer)
    document.removeEventListener('visibilitychange', refresh)
    window.removeEventListener('focus', refresh)
  })
}
