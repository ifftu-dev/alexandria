import { mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, expect, test, vi } from 'vitest'
import AppOpening from './AppOpening.vue'

// jsdom has no Web Animations; this one never ends by itself.
const cancel = vi.fn()
let hidden = false
let opening: VueWrapper | undefined
beforeEach(() => {
  vi.useFakeTimers()
  hidden = false
  Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden })
  Element.prototype.animate = vi.fn(() => ({ cancel, currentTime: 0, effect: null, finished: new Promise(() => {}) }) as unknown as Animation)
})
afterEach(() => {
  opening?.unmount()
  opening = undefined
  document.body.innerHTML = ''
  Reflect.deleteProperty(document, 'hidden')
  Reflect.deleteProperty(Element.prototype, 'animate')
  cancel.mockClear()
  vi.useRealTimers()
})

function addLogo(): HTMLElement {
  const logo = document.createElement('div')
  logo.setAttribute('data-launch-target', '')
  logo.getBoundingClientRect = () => new DOMRect(20, 30, 30, 30)
  document.body.append(logo)
  return logo
}
function open(props: { ready: boolean; failed?: boolean }): VueWrapper {
  opening = mount(AppOpening, { props, attachTo: document.body })
  return opening
}
const shown = () => opening!.find('[data-opening]').exists()

test('the mark holds through a slow start, flies once ready with the logo hidden, and any key skips to the end', async () => {
  const logo = addLogo()
  open({ ready: false })
  await vi.advanceTimersByTimeAsync(20_000)
  expect(shown()).toBe(true)
  expect(Element.prototype.animate).not.toHaveBeenCalled()

  await opening!.setProps({ ready: true })
  expect(Element.prototype.animate).toHaveBeenCalled()
  expect(logo.hasAttribute('data-launch-arriving')).toBe(true)

  document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }))
  await opening!.vm.$nextTick()
  expect(shown()).toBe(false)
  expect(logo.hasAttribute('data-launch-arriving')).toBe(false)
  expect(cancel).toHaveBeenCalled()
})

test('an opening whose animations never report an end still ends', async () => {
  const logo = addLogo()
  open({ ready: true })
  expect(shown()).toBe(true)
  await vi.advanceTimersByTimeAsync(2500)
  expect(shown()).toBe(false)
  expect(logo.hasAttribute('data-launch-arriving')).toBe(false)
})

test('input during startup keeps the mark up until the app is ready, then nothing plays', async () => {
  addLogo()
  open({ ready: false })
  document.dispatchEvent(new Event('pointerdown'))
  await opening!.vm.$nextTick()
  expect(shown()).toBe(true)
  await opening!.setProps({ ready: true })
  expect(shown()).toBe(false)
  expect(Element.prototype.animate).not.toHaveBeenCalled()
})

test('a window still hidden plays when it is shown, and is not held back if it never says so', async () => {
  addLogo()
  hidden = true
  open({ ready: true })
  expect(Element.prototype.animate).not.toHaveBeenCalled()
  hidden = false
  document.dispatchEvent(new Event('visibilitychange'))
  expect(Element.prototype.animate).toHaveBeenCalled()
  opening!.unmount()

  hidden = true
  open({ ready: true })
  await vi.advanceTimersByTimeAsync(1000)
  expect(shown()).toBe(false)
})

test('a startup error takes the mark away, so nothing lies over its message', () => {
  open({ ready: false, failed: true })
  expect(shown()).toBe(false)
})
