/**
 * iOS on-screen keyboard handling.
 *
 * WKWebView does not shrink the page when the keyboard opens. Instead it
 * slides the whole web view up to reveal the focused field, which pushes
 * the top bar under the notch and leaves controls below the field (the
 * Unlock button, for one) hidden behind the keyboard's toolbar.
 *
 * While the keyboard is open this sizes the app to the visual viewport
 * (the space above the keyboard and its toolbar), undoes the slide, and
 * scrolls the focused field into view inside the app's own scroll areas.
 * `html.keyboard-open` lets CSS hide bottom chrome that would otherwise
 * sit on top of the keyboard.
 */

/** Below this many pixels of lost height the viewport change is not a keyboard. */
const KEYBOARD_MIN_PX = 120

export interface KeyboardViewport {
  open: boolean
  /** Visible height above the keyboard, in CSS pixels. */
  height: number
}

/** Whether the keyboard is open, from the layout and visual viewport heights. */
export function keyboardViewport(layoutHeight: number, visualHeight: number): KeyboardViewport {
  const open = layoutHeight - visualHeight >= KEYBOARD_MIN_PX
  return { open, height: Math.round(visualHeight) }
}

function isTextField(el: Element | null): el is HTMLElement {
  if (!(el instanceof HTMLElement)) return false
  if (el.isContentEditable || el instanceof HTMLTextAreaElement || el instanceof HTMLSelectElement) return true
  if (!(el instanceof HTMLInputElement)) return false
  return !['button', 'checkbox', 'radio', 'range', 'submit', 'reset', 'file', 'color'].includes(el.type)
}

/**
 * Reveal the focused field. A short form (sign-in, unlock) comes into view
 * whole, so its submit button sits above the keyboard too.
 */
function revealFocused(visibleHeight: number) {
  const el = document.activeElement
  if (!isTextField(el)) return
  const form = el.closest('form')
  const available = el.closest('[data-modal-body]')?.clientHeight ?? visibleHeight
  const target = form && form.getBoundingClientRect().height <= available ? form : el
  target.scrollIntoView({ block: 'nearest', inline: 'nearest' })
}

export function installKeyboardViewport(): () => void {
  const vv = window.visualViewport
  if (!vv) return () => {}
  const root = document.documentElement
  let open = false
  let restingHeight = root.clientHeight
  let width = root.clientWidth
  let revealFrame = 0
  let modalResize: ResizeObserver | undefined

  const undoSlide = () => {
    if (window.scrollX !== 0 || window.scrollY !== 0) window.scrollTo(0, 0)
  }

  const stopReveal = () => {
    cancelAnimationFrame(revealFrame)
    modalResize?.disconnect()
    modalResize = undefined
  }

  const reveal = (visibleHeight: number) => {
    stopReveal()
    // Let the smaller viewport paint first.
    revealFrame = requestAnimationFrame(() => {
      revealFrame = requestAnimationFrame(() => {
        revealFocused(visibleHeight)
        // Reduced motion gives every property a near-zero transition, so a
        // modal can keep its old height for a few frames. Reveal again once
        // its scroll area has really shrunk.
        const body = document.activeElement?.closest('[data-modal-body]')
        if (!body || typeof ResizeObserver === 'undefined') return
        modalResize = new ResizeObserver(() => revealFocused(visibleHeight))
        modalResize.observe(body)
      })
    })
  }

  const clear = () => {
    stopReveal()
    root.style.removeProperty('--app-height')
    root.style.removeProperty('--keyboard-top')
    root.classList.remove('keyboard-open')
    open = false
  }

  const position = () => {
    if (!open) return
    undoSlide()
    root.style.setProperty('--keyboard-top', `${Math.max(0, vv.offsetTop)}px`)
  }

  const update = () => {
    // Android adjustResize can shrink both viewports. Keep the resting
    // height during editing, but use the current width after rotation.
    const editing = isTextField(document.activeElement)
    if (width !== root.clientWidth || (!editing && !open)) {
      width = root.clientWidth
      restingHeight = root.clientHeight
    }
    const next = keyboardViewport(Math.max(restingHeight, root.clientHeight), vv.height)
    // WKWebView can leave only the input accessory visible while the
    // keyboard dismisses or a hardware keyboard is attached.
    const accessory = (editing || open) && root.clientHeight - vv.height >= 36
    if ((next.open || accessory) && vv.scale === 1) {
      open = true
      root.style.setProperty('--app-height', `${next.height}px`)
      root.classList.add('keyboard-open')
      position()
      reveal(next.height)
    } else if (open) {
      clear()
      undoSlide()
    }
  }

  vv.addEventListener('resize', update)
  vv.addEventListener('scroll', position)
  window.addEventListener('resize', update)
  window.addEventListener('scroll', position)
  document.addEventListener('focusin', update)
  update()
  return () => {
    vv.removeEventListener('resize', update)
    vv.removeEventListener('scroll', position)
    window.removeEventListener('resize', update)
    window.removeEventListener('scroll', position)
    document.removeEventListener('focusin', update)
    clear()
  }
}
