import { expect, test, type Page } from '@playwright/test'

// The opening over the production App.vue and router. Its animations are held
// at a chosen moment, so what is on screen is checked without racing the clock.

declare global { interface Window { opening: Animation[]; openingMs: () => number; seek: (ms: number) => void } }

async function hold(page: Page) {
  await page.addInitScript(() => {
    window.opening = []
    window.openingMs = () => Math.max(...window.opening.map(a => Number(a.effect!.getComputedTiming().endTime)))
    window.seek = ms => { for (const animation of window.opening) animation.currentTime = ms }
    const animate = Element.prototype.animate
    Element.prototype.animate = function (frames, options) {
      const animation = animate.call(this, frames, options)
      if (typeof options === 'object' && options.fill === 'both') {
        animation.pause()
        window.opening.push(animation)
      }
      return animation
    }
    // The opening's own time limit would end a held one.
    const timer = window.setTimeout
    window.setTimeout = ((run: TimerHandler, ms?: number, ...rest: unknown[]) =>
      [2100, 1250, 900].includes(ms ?? 0) ? 0 : timer(run, ms, ...rest)) as typeof window.setTimeout
  })
}
async function boot(page: Page, query: string) {
  await page.goto(`/tests/desktop-ui/?screen=cold-boot&${query}`)
}
const held = (page: Page) => expect.poll(() => page.evaluate(() => window.opening.length)).toBeGreaterThan(0)
const seek = async (page: Page, ms: number) => {
  await page.evaluate(at => { window.seek(at) }, ms)
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))))
}
const box = (page: Page, selector: string) => page.locator(selector).evaluate(el => {
  const { x, y, width, height } = el.getBoundingClientRect()
  return { x, y, width, height }
})
const opacity = (page: Page, selector: string) => page.locator(selector).evaluate(el => Number(getComputedStyle(el).opacity))
const MARK = '.app-opening__mark svg'
const LOGO = '[data-launch-target]'

for (const viewport of [{ width: 402, height: 874 }, { width: 1280, height: 800 }]) {
  for (const { name, query, ms } of [
    { name: 'welcome', query: 'profiles=none', ms: 1500 },
    { name: 'wallet picker', query: 'profiles=locked', ms: 650 },
  ]) {
    test(`${name} at ${viewport.width}px: one mark goes from the centre onto the logo`, async ({ page }) => {
      await page.setViewportSize(viewport)
      await hold(page)
      await boot(page, query)
      await held(page)
      expect(await page.evaluate(() => window.openingMs())).toBeLessThanOrEqual(ms)

      await seek(page, 0)
      const start = await box(page, MARK)
      expect(start.x + start.width / 2).toBeCloseTo(viewport.width / 2, 0)
      expect(start.y + start.height / 2).toBeCloseTo(viewport.height / 2, 0)
      expect(start.width).toBeCloseTo(96, 0)
      await expect(page.locator(LOGO)).toBeHidden()
      expect(await opacity(page, 'h1')).toBe(0)

      await page.evaluate(() => document.fonts.ready)
      await seek(page, ms - 1)
      const [mark, logo] = [await box(page, MARK), await box(page, LOGO)]
      for (const side of ['x', 'y', 'width', 'height'] as const) expect(Math.abs(mark[side] - logo[side])).toBeLessThan(0.6)

      await page.evaluate(() => { for (const animation of window.opening) animation.finish() })
      await expect(page.locator('[data-opening]')).toHaveCount(0)
      await expect(page.locator(LOGO)).toBeVisible()
      expect(await opacity(page, 'h1')).toBe(1)
      // Nothing replays once the opening lets go.
      expect(await page.evaluate(() => document.getAnimations().some(a => (a as CSSAnimation).animationName === 'scene-sweep'))).toBe(false)
    })
  }
}

test('the welcome builds up: sky, lighthouse, light, words, buttons', async ({ page }) => {
  await page.setViewportSize({ width: 402, height: 874 })
  await hold(page)
  await boot(page, 'profiles=none')
  await held(page)
  const levels = async (ms: number) => {
    await seek(page, ms)
    return Promise.all(['[data-launch="sky"]', '.scene__tower', '.scene__beam', 'h1', '[data-restore]'].map(s => opacity(page, s)))
  }
  expect(await levels(160)).toEqual([0, 0, 0, 0, 0])
  const [sky, tower, beam, title, restore] = await levels(740)
  expect(sky).toBe(1)
  expect(tower).toBeGreaterThan(0.5)
  expect([beam, title, restore]).toEqual([0, 0, 0])
  expect((await levels(1499))[4]).toBeGreaterThan(0.99)
})

test('every launch onto the welcome plays the whole opening', async ({ page }) => {
  // An earlier build kept this key and shortened the later launches.
  await page.addInitScript(() => localStorage.setItem('alexandria-opening-seen', '1'))
  await hold(page)
  for (const launch of [1, 2, 3]) {
    await boot(page, 'profiles=none')
    await held(page)
    expect(await page.evaluate(() => window.openingMs()), `launch ${launch}`).toBeGreaterThan(1400)
    await seek(page, 300)
    expect(await opacity(page, '.scene__tower')).toBe(0)
    await page.evaluate(() => { for (const animation of window.opening) animation.finish() })
    await expect(page.locator('[data-opening]')).toHaveCount(0)
    expect(await opacity(page, '.scene__tower')).toBe(1)
  }
})

test('the title is where it belongs while it arrives, so the water line does not move', async ({ page }) => {
  await page.setViewportSize({ width: 402, height: 874 })
  await hold(page)
  await boot(page, 'profiles=none')
  await held(page)
  const words = () => page.locator('.ob').evaluate(el => parseFloat(getComputedStyle(el).getPropertyValue('--words')))
  await page.evaluate(() => document.fonts.ready)
  await seek(page, 0)
  const before = await words()
  await page.evaluate(() => { for (const animation of window.opening) animation.finish() })
  await expect(page.locator('[data-opening]')).toHaveCount(0)
  const real = await page.locator('.ob').evaluate(el => el.getBoundingClientRect().bottom - el.querySelector('h1')!.getBoundingClientRect().top)
  expect(Math.abs(before - real)).toBeLessThan(2)
})

test('Reduced crossfades in place; Off opens at once', async ({ page }) => {
  await hold(page)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await boot(page, 'profiles=none')
  await held(page)
  expect(await page.evaluate(() => window.openingMs())).toBe(300)
  await seek(page, 150)
  expect((await box(page, MARK)).width).toBeCloseTo(96, 0)
  expect(await opacity(page, LOGO)).toBeCloseTo(0.5, 1)

  await page.addInitScript(() => localStorage.setItem('alexandria-motion', 'off'))
  await boot(page, 'profiles=none')
  await expect(page.getByRole('button', { name: 'Get started', exact: true })).toBeVisible()
  await expect(page.locator('[data-opening]')).toHaveCount(0)
  expect(await page.evaluate(() => window.opening.length)).toBe(0)
})

test('a press during the opening ends it and still reaches its button', async ({ page }) => {
  await hold(page)
  await boot(page, 'profiles=none')
  await held(page)
  await page.getByRole('button', { name: 'Get started', exact: true }).click()
  await expect(page.locator('[data-opening]')).toHaveCount(0)
  await expect(page.locator('#app form')).toBeVisible()
})

test('a slow start keeps the mark still in the centre and words come only when it is late', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=motion&boot=1800')
  const first = await box(page, MARK)
  await page.waitForTimeout(1300)
  expect(await box(page, MARK)).toEqual(first)

  await page.goto('/tests/desktop-ui/?screen=startup')
  const text = page.getByText('Initializing…').locator('..')
  expect(await text.evaluate(el => Number(getComputedStyle(el).opacity))).toBeLessThan(0.1)
  await expect(text).toHaveCSS('opacity', '1')
})
