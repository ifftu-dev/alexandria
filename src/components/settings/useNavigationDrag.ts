import { computed, onBeforeUnmount, shallowRef } from 'vue'

const SCROLLER = '[data-settings-body], [data-modal-body]'

export type DragList = 'mobile-active' | 'mobile-available' | 'desktop-item' | 'desktop-section' | 'home-section'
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
  interface Lift {
    row: DragRow
    label: string
    width: number
    height: number
    grabX: number
    grabY: number
    container: HTMLElement
    slots: { id: string; top: number; bottom: number }[]
  }
  const preview = shallowRef<(Lift & { x: number; y: number }) | null>(null)
  let start: { id: number; x: number; y: number; lift: Lift } | null = null
  // Hit-test the stationary slots, even while their cards slide out of the way.
  const offsets = computed(() => {
    const result = new Map<string, number>()
    const lift = start?.lift
    const to = target.value
    if (!lift || !to || lift.row.list !== to.list) return result
    const slots = lift.slots
    const from = slots.findIndex(slot => slot.id === lift.row.id)
    const over = slots.findIndex(slot => slot.id === to.id)
    if (from < 0 || over < 0) return result
    const dest = over + Number(to.edge === 'after') - Number(from < over)
    const slot = slots[from]!
    const gap = slots.length > 1 ? slots[1]!.top - slots[0]!.bottom : 0
    const distance = lift.height + gap
    for (let i = Math.min(from, dest); i <= Math.max(from, dest); i++) {
      const current = slots[i]!
      if (i !== from) result.set(current.id, from < dest ? -distance : distance)
    }
    result.set(slot.id, dest < from ? slots[dest]!.top - slot.top : slots[dest]!.bottom - slot.bottom)
    return result
  })

  function rowStyle(list: DragList, id: string) {
    if (source.value?.list !== list) return
    return { transform: `translateY(${offsets.value.get(id) ?? 0}px)` }
  }

  let scroll: HTMLElement | null = null
  let frame = 0
  let enteredEdge = 0
  let x = 0
  let y = 0

  function locate() {
    if (!source.value) return null
    const element = document.elementFromPoint?.(x, y)
    const lift = start?.lift
    const bounds = lift?.container.getBoundingClientRect()
    // The desktop grip is on the right edge. Allow a small sideways drift
    // within the editor without snapping the gap back to the original row.
    const beside = bounds && lift?.row.list.startsWith('desktop-') &&
      x >= bounds.left - 36 && x <= bounds.right + 36 && y >= bounds.top && y <= bounds.bottom &&
      element?.closest(SCROLLER) === scroll && !element?.closest('[data-nav-actions]')
    if (lift && bounds && lift.slots.length && (lift.container.contains(element ?? null) || beside)) {
      const localY = y - bounds.top
      const slot = lift.slots.find((item, index) => {
        const next = lift.slots[index + 1]
        return !next || localY < (item.bottom + next.top) / 2
      })!
      const origin = lift.slots.find(item => item.id === lift.row.id)
      const midpoint = (slot.top + slot.bottom) / 2
      // Favor the direction of travel on a center hit, including fractional CSS pixels.
      const after = localY > midpoint + (origin && origin.top < slot.top ? -1 : 1)
      return placement(source.value, { list: lift.row.list, id: slot.id }, after)
    }
    const hit = element?.closest<HTMLElement>('[data-drop-zone]')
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
    // Tab panels stay mounted: only a rendered action bar narrows the edge.
    const actions = Array.from(scroll.querySelectorAll('[data-nav-actions]')).find(el => el.getClientRects().length)
    const bottom = actions?.getBoundingClientRect().top ?? r.bottom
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
    const lift = start.lift
    source.value = lift.row
    preview.value = {
      ...lift,
      x: Math.max(6, Math.min(x - lift.grabX, window.innerWidth - lift.width - 6)),
      y: Math.max(6, Math.min(y - lift.grabY, window.innerHeight - lift.height - 6)),
    }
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
    const card = handle.closest<HTMLElement>('.sort-row')
    const container = card?.parentElement
    if (!card || !container) return
    const rect = card.getBoundingClientRect()
    const top = container.getBoundingClientRect().top
    const slots = Array.from(container.querySelectorAll<HTMLElement>(':scope > [data-drop-id]'), item => {
      const bounds = item.getBoundingClientRect()
      return { id: item.dataset.dropId!, top: bounds.top - top, bottom: bounds.bottom - top }
    })
    start = {
      id: event.pointerId, x: event.clientX, y: event.clientY,
      lift: {
        row: { list, id }, label, container, slots, width: rect.width, height: rect.height,
        grabX: event.clientX - rect.left, grabY: event.clientY - rect.top,
      },
    }
    scroll = handle.closest(SCROLLER)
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
  return { begin, cancel, state, preview, rowStyle }
}
