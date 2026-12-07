import { watch, type Ref } from 'vue'
import { useLocalApi } from './useLocalApi'
import { getProfileSessionToken } from './profileSession'

/** Track the current text lesson once its renderer has laid out the content. */
export function useReadingPosition(
  courseId: string,
  readyLesson: Ref<string | null>,
  scroller: Ref<HTMLElement | null>,
  revealControls: () => void,
) {
  const { invoke } = useLocalApi()
  let recordScroll: (() => void) | undefined

  watch([readyLesson, scroller], ([elementId, el], _, onCleanup) => {
    if (!elementId || !el) return
    const session = getProfileSessionToken()
    const key = { courseId, elementId }
    let current = true
    let top = el.scrollTop
    let saved: number | null = top
    let moved = false
    let timer: ReturnType<typeof setTimeout> | undefined

    function save() {
      timer = undefined
      if (saved === top || session !== getProfileSessionToken()) return
      const offset = top
      saved = offset
      const write = offset === 0
        ? invoke('clear_reading_position', key)
        : invoke('save_reading_position', { ...key, scrollTop: offset })
      void write.catch(error => {
        if (saved === offset) saved = null
        console.warn('Failed to save reading position:', error)
      })
    }

    recordScroll = () => {
      const offset = Math.max(0, el.scrollTop)
      if (top === offset) return
      moved = true
      top = offset
      if (!timer) timer = setTimeout(save, 400)
    }

    onCleanup(() => {
      current = false
      clearTimeout(timer)
      save()
      recordScroll = undefined
    })

    void invoke<number | null>('get_reading_position', key).then(offset => {
      if (!current || moved || el.scrollTop !== top || offset == null) return
      el.scrollTop = offset
      top = el.scrollTop
      saved = top
      revealControls()
    }).catch(error => console.warn('Failed to restore reading position:', error))
  }, { flush: 'post' })

  return () => recordScroll?.()
}
