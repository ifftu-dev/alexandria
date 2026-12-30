import { readFileSync } from 'node:fs'
import { afterEach, expect, it, vi } from 'vitest'

const read = (name) => readFileSync(new URL(name, import.meta.url), 'utf8')

let openDetector = () => new Promise(() => {})
vi.mock('./vendor/movenet.js', () => ({ openDetector: () => openDetector() }))

afterEach(() => {
  vi.resetModules()
  delete window.alex
})

const progress = []
async function openLesson() {
  document.documentElement.innerHTML = read('index.html')
  let host = () => {}
  progress.length = 0
  track.stop.mockClear()
  window.alex = {
    progress: async (info) => void progress.push(info),
    onHost: (fn) => (host = fn),
    ready: () => {},
    requestCapability: async () => ({ granted: true }),
    complete: async () => {},
  }
  HTMLCanvasElement.prototype.getContext = () =>
    new Proxy({}, { get: () => () => {} })
  await import('./app.js')
  host({
    type: 'init',
    payload: { mode: 'author', content: {}, granted_capabilities: ['camera'] },
  })
  return host
}

const $ = (id) => document.getElementById(id)
const settle = () => new Promise((resolve) => setTimeout(resolve))

const track = { stop: vi.fn() }
const cameraOpens = async () => ({
  getTracks: () => [track],
  getVideoTracks: () => [track],
})
HTMLMediaElement.prototype.play = async () => {}

it("shows the start-up steps on the host's progress card, then a failure in the error tone", async () => {
  let fail
  navigator.mediaDevices = {
    getUserMedia: () => new Promise((_, reject) => (fail = reject)),
  }
  await openLesson()

  $('start').click()
  await settle()
  expect(progress.map((p) => p?.step)).toEqual([0, 1])
  expect(progress.at(-1)).toEqual({
    title: 'Starting your camera',
    detail: 'Step 2 of 2: Starting your camera…',
    step: 1,
    steps: 2,
  })
  expect($('start').hidden).toBe(true)

  fail(Error('Camera unavailable.'))
  await settle()
  expect(progress.at(-1)).toBeNull()
  expect($('start').hidden).toBe(false)
  expect($('status').textContent).toBe('Camera unavailable.')
  expect($('status').dataset.tone).toBe('error')
})

it.each(['stop', 'camera', 'ml_inference'])('releases the live preview during model startup on %s', async (reason) => {
  let finishPreparing
  const close = vi.fn()
  openDetector = vi.fn(
    () => new Promise((resolve) => (finishPreparing = resolve)),
  )
  navigator.mediaDevices = { getUserMedia: vi.fn(cameraOpens) }
  const host = await openLesson()

  $('start').click()
  await vi.waitFor(() => expect(openDetector).toHaveBeenCalled())
  expect(progress.at(-1)).toBeNull()
  expect($('views').hasAttribute('data-live')).toBe(true)
  expect($('idle').hidden).toBe(true)
  expect($('feedback').textContent).toBe('Getting pose tracking ready…')
  expect($('record').disabled).toBe(true)

  expect(navigator.mediaDevices.getUserMedia).toHaveBeenCalledWith(
    expect.objectContaining({ audio: false }),
  )
  if (reason === 'stop') $('stop').click()
  else host({ type: 'capability_revoked', payload: { name: reason } })
  expect(track.stop).toHaveBeenCalledTimes(1)
  expect($('camera').srcObject).toBeNull()
  expect($('views').hasAttribute('data-live')).toBe(false)
  const detect = vi.fn()
  finishPreparing({ close, detect })
  await settle()
  expect(close).toHaveBeenCalledTimes(1)
  expect(detect).not.toHaveBeenCalled()
  expect($('status').textContent).toBe('Camera stopped.')
})
