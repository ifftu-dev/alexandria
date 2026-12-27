import { readFile } from 'node:fs/promises'
import { expect, test, type Page } from '@playwright/test'

// Built-in plugin screens run as they ship, with a stand-in for the host.

/** Open `slug`'s screen. `held` files are not served until the returned
 *  function is called. */
async function openScreen(page: Page, slug: string, content: unknown, held?: string) {
  let release = () => {}
  const released = new Promise<void>((resolve) => { release = resolve })
  await page.route('https://plugin.test/**', async (route) => {
    const path = new URL(route.request().url()).pathname
    if (held && path.endsWith(held)) await released
    const type = path.endsWith('.html') ? 'text/html' : path.endsWith('.css') ? 'text/css' : 'text/javascript'
    await route.fulfill({ contentType: type, body: await readFile(`plugins/builtin/${slug}/ui${path}`) })
  })
  await page.addInitScript((lesson) => {
    let host: (message: unknown) => void = () => {}
    const init = { mode: 'learn', content: lesson, granted_capabilities: ['camera', 'ml_inference'] }
    Object.assign(window, { alex: {
      progress: async (info: unknown) => { document.documentElement.dataset.card = info ? 'shown' : 'hidden' },
      onHost: (listener: typeof host) => { host = listener },
      ready: () => setTimeout(() => host({ type: 'init', payload: init })),
      requestCapability: async () => ({ granted: true }),
      persistState: async () => {},
      complete: async () => {},
    } })
  }, content)
  await page.goto('https://plugin.test/index.html')
  return release
}

test('the workout camera shows its picture before the pose model has loaded', async ({ page }) => {
  // A drawn picture stands in for the camera.
  await page.addInitScript(() => {
    const getUserMedia = async () => {
      const canvas = document.createElement('canvas')
      const ctx = canvas.getContext('2d')!
      setInterval(() => { ctx.fillStyle = `hsl(${performance.now() % 360} 80% 50%)`; ctx.fillRect(0, 0, 300, 150) }, 33)
      return canvas.captureStream(30)
    }
    Object.defineProperty(navigator, 'mediaDevices', { value: { getUserMedia } })
  })
  const release = await openScreen(page, 'workout-assist', { preset: 'arm-raise' }, 'movenet.js')
  await page.getByRole('button', { name: 'Start camera' }).click()

  const camera = page.locator('#camera')
  await expect.poll(() => camera.evaluate((video: HTMLVideoElement) => video.readyState >= 2 && !video.paused)).toBe(true)
  await expect(camera).toBeVisible()
  await expect(page.locator('#idle')).toBeHidden()
  await expect(page.locator('html')).toHaveAttribute('data-card', 'hidden')
  await expect(page.locator('#feedback')).toHaveText('Getting pose tracking ready…')

  await page.getByRole('button', { name: 'Stop camera' }).click()
  await expect(page.locator('#status')).toHaveText('Camera stopped.')
  release()
})

test('a 3D model is redrawn at every step of a pinch', async ({ page }) => {
  await page.addInitScript(() => {
    // Made-up pointers cannot be captured.
    Element.prototype.setPointerCapture = Element.prototype.releasePointerCapture = () => {}
    const draw = WebGL2RenderingContext.prototype.drawElements
    WebGL2RenderingContext.prototype.drawElements = function (...args) {
      Object.assign(window, { drew: true })
      return draw.apply(this, args)
    }
  })
  await openScreen(page, 'model-explorer', { model: { builtin: 'dna' } })
  await expect(page.locator('html')).toHaveAttribute('data-card', 'hidden', { timeout: 20_000 })

  const result = await page.locator('canvas').evaluate(async (canvas) => {
    const state = window as unknown as { drew: boolean }
    const frame = () => new Promise(requestAnimationFrame)
    const box = canvas.getBoundingClientRect()
    const touch = (type: string, pointerId: number, offset: number) => canvas.dispatchEvent(new PointerEvent(type, {
      pointerId, pointerType: 'touch', bubbles: true, clientX: box.x + box.width / 2, clientY: box.y + box.height / 2 + offset,
    }))
    /** Steps after which a frame was drawn. */
    async function redrawn(step: (i: number) => void) {
      let count = 0
      for (let i = 1; i <= 20; i++) {
        state.drew = false
        step(i)
        await frame()
        await frame()
        if (state.drew) count++
      }
      return count
    }
    const settle = async () => { for (let i = 0; i < 40; i++) await frame() }

    touch('pointerdown', 1, -40)
    touch('pointerdown', 2, 40)
    await settle()
    const still = await redrawn(() => {})
    const pinch = await redrawn((i) => { touch('pointermove', 1, -40 - i); touch('pointermove', 2, 40 + i) })
    touch('pointerup', 1, -60)
    touch('pointerup', 2, 60)
    return { still, pinch }
  })
  expect(result).toEqual({ still: 0, pinch: 20 })
})
