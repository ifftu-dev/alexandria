import { onBeforeUnmount, shallowRef } from 'vue'

export type DragList = 'mobile-active' | 'mobile-available' | 'desktop-item' | 'desktop-section'
export interface DragRow {
  list: DragList
  id: string
}
export interface Placement extends DragRow {
  edge: 'before' | 'after' | 'swap' | 'remove'
}

// One pointer path for mouse, pen and touch. Keep the draft unchanged until release.
export function useNavigationDrag(
  placement: (source: DragRow, target: DragRow, after: boolean) => Placement | null,
  commit: (source: DragRow, target: Placement) => void,
) {
  const source = shallowRef<DragRow | null>(null)
  const target = shallowRef<Placement | null>(null)
  const preview = shallowRef<{ x: number; y: number; label: string } | null>(null)
  let start: { id: number; x: number; y: number; row: DragRow; label: string } | null = null
  let scroll: HTMLElement | null = null
  let frame = 0
  let enteredEdge = 0
  let x = 0
  let y = 0

  function locate() {
    if (!source.value) return null
    const hit = document.elementFromPoint?.(x, y)?.closest<HTMLElement>('[data-drop-zone]')
    // DOM-only tests and older webviews may have no point lookup.
    const row = hit ?? (!document.elementFromPoint && Array.from(document.querySelectorAll<HTMLElement>('[data-drop-zone]')).find(el => {
      const rect = el.getBoundingClientRect()
      return rect.height && x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom
    }))
    if (!row) return null
    const rect = row.getBoundingClientRect()
    return placement(source.value, {
      list: row.dataset.dropZone as DragList,
      id: row.dataset.dropId ?? '',
    }, y > rect.top + rect.height / 2 + 1)
  }

  function autoScroll() {
    frame = 0
    if (!scroll || !source.value) return
    const r = scroll.getBoundingClientRect()
    if (x < r.left || x > r.right || y < r.top || y > r.bottom) return
    const bottom = scroll.querySelector('[data-nav-actions]')?.getBoundingClientRect().top ?? r.bottom
    const delta = Math.max(0, y - Math.min(r.bottom, bottom) + 40) - Math.max(0, r.top + 40 - y)
    if (!delta) {
      enteredEdge = 0
      return
    }
    // Let users lift an item near the edge without moving the list under them.
    if (!enteredEdge) enteredEdge = performance.now()
    if (performance.now() - enteredEdge < 150) {
      frame = requestAnimationFrame(autoScroll)
      return
    }
    const before = scroll.scrollTop
    scroll.scrollTop += Math.sign(delta) * Math.min(14, Math.ceil(Math.abs(delta) / 3))
    if (scroll.scrollTop !== before) {
      target.value = locate()
      frame = requestAnimationFrame(autoScroll)
    }
  }

  function move(event: PointerEvent) {
    if (!start || event.pointerId !== start.id) return
    x = event.clientX
    y = event.clientY
    if (!source.value && Math.hypot(x - start.x, y - start.y) < 5) return
    source.value = start.row
    preview.value = { x: Math.max(8, Math.min(x + 14, window.innerWidth - 204)), y: Math.max(8, Math.min(y + 12, window.innerHeight - 52)), label: start.label }
    target.value = locate()
    if (scroll && !frame) frame = requestAnimationFrame(autoScroll)
  }

  function end(event: PointerEvent) {
    if (event.pointerId !== start?.id) return
    x = event.clientX
    y = event.clientY
    const from = source.value
    const to = locate()
    cancel()
    if (from && to) commit(from, to)
  }

  function escape(event: KeyboardEvent) {
    if (event.key === 'Escape') {
      event.stopPropagation()
      cancel()
    }
  }

  function cancel() {
    if (frame) cancelAnimationFrame(frame)
    frame = 0
    enteredEdge = 0
    start = scroll = null
    source.value = target.value = preview.value = null
    window.removeEventListener('pointermove', move)
    window.removeEventListener('pointerup', end)
    window.removeEventListener('pointercancel', cancel)
    window.removeEventListener('keydown', escape, true)
    window.removeEventListener('blur', cancel)
  }

  function begin(list: DragList, id: string, label: string, event: PointerEvent) {
    if (start || id === 'more' || event.button !== 0) return
    const handle = event.currentTarget as HTMLElement
    event.preventDefault()
    if (event.isTrusted) handle.setPointerCapture(event.pointerId)
    start = { id: event.pointerId, x: event.clientX, y: event.clientY, row: { list, id }, label }
    scroll = handle.closest('[data-settings-body]')
    window.addEventListener('pointermove', move)
    window.addEventListener('pointerup', end)
    window.addEventListener('pointercancel', cancel)
    window.addEventListener('keydown', escape, true)
    window.addEventListener('blur', cancel)
  }

  function state(list: DragList, id: string) {
    if (source.value?.list === list && source.value.id === id) return 'dragging'
    if (target.value?.list === list && target.value.id === id) return target.value.edge
    return undefined
  }

  onBeforeUnmount(cancel)
  return { begin, cancel, state, preview }
}
