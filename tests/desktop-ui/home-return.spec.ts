import { devices, expect, test, type Page } from '@playwright/test'
import { navigateShell, openShell, tabBar } from './appShellHelpers'

// Coming back to Home, and leaving it, on a phone. iOS plays its own
// back/forward swipe over snapshots of the two pages and then uncovers the live
// one: whatever the live page still animates at that point reads as a flash.
// So these read every frame from the first one that shows the new page.

const { defaultBrowserType: _, ...PHONE } = devices['iPhone 15']
test.use(PHONE)

interface Frame { home: boolean, cards: number, card: number, list: number, route: number, bar: number, tab: string, title: string }
declare global { interface Window { homeFrames: Frame[] } }

/** Record what each frame shows, with the backend answering as slowly as a real one. */
async function record(page: Page) {
  await page.evaluate(() => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (command: string, args?: unknown) => Promise<unknown>, slowed?: boolean } }).__TAURI_INTERNALS__
    if (!internals.slowed) {
      internals.slowed = true
      const invoke = internals.invoke
      internals.invoke = async (command, args) => {
        await new Promise(done => setTimeout(done, 40))
        return invoke(command, args)
      }
    }
    const shown = (element: Element | null, until: Element | null = null) => {
      let value = 1
      for (let node = element; node && node !== until; node = node.parentElement) value *= Number(getComputedStyle(node).opacity)
      return value
    }
    const recording: Frame[] = window.homeFrames = []
    const sample = () => {
      if (window.homeFrames !== recording) return
      const route = document.querySelector('main > div')
      const cards = document.querySelectorAll('[data-testid="home-learning-card"]')
      const goal = document.querySelector('.goal-card')
      const tab = document.querySelector('[data-testid="mobile-tab-home"]')!
      recording.push({
        home: !!document.querySelector('.home-greeting'),
        cards: cards.length,
        card: cards.length ? Math.min(...[...cards].map(card => shown(card, route))) : 0,
        list: shown(goal, route),
        route: shown(route),
        bar: Number(getComputedStyle(tab, '::before').opacity),
        tab: getComputedStyle(tab).color,
        title: cards[0]?.querySelector('h3')?.textContent ?? '',
      })
      requestAnimationFrame(sample)
    }
    requestAnimationFrame(sample)
  })
}
/** The frames since `record`, from the first that shows Home (or the page after it). */
async function framesOf(page: Page, home: boolean): Promise<Frame[]> {
  await expect.poll(() => page.evaluate(home => window.homeFrames[window.homeFrames.length - 1]?.home === home, home)).toBe(true)
  await page.waitForTimeout(700)
  const frames = await page.evaluate(() => { const taken = window.homeFrames; window.homeFrames = []; return taken })
  return frames.slice(frames.findIndex(frame => frame.home === home))
}
async function homeThenSettings(page: Page) {
  await openShell(page, '/settings', { theme: 'dark', call: false, covers: true, motion: 'system', extra: '&platform=ios' })
  await page.evaluate(() => { document.documentElement.dataset.accent = 'lime' })
  await tabBar(page).getByRole('button', { name: 'Home', exact: true }).tap()
  await expect(page.getByTestId('home-learning-card').first()).toBeVisible()
  await page.waitForTimeout(600)
}

test('swiping back from Home and forward again: neither page moves once it is uncovered', async ({ page }) => {
  await homeThenSettings(page)
  for (const visit of [1, 2, 3]) {
    await record(page)
    await page.goBack()
    const away = await framesOf(page, false)
    const rest = away[away.length - 1]!
    expect(new Set(away.map(frame => frame.tab)), `Home tab colour, visit ${visit}`).toEqual(new Set([rest.tab]))
    expect(Math.max(...away.map(frame => frame.bar)), `Home tab bar, visit ${visit}`).toBe(0)
    expect(Math.min(...away.map(frame => frame.route)), `Settings, visit ${visit}`).toBe(1)

    await record(page)
    await page.goForward()
    const back = await framesOf(page, true)
    expect(Math.min(...back.map(frame => frame.cards)), `cards, visit ${visit}`).toBeGreaterThan(0)
    expect(Math.min(...back.map(frame => frame.card * frame.route)), `card opacity, visit ${visit}`).toBe(1)
    expect(Math.min(...back.map(frame => frame.list)), `goal opacity, visit ${visit}`).toBe(1)
    expect(Math.min(...back.map(frame => frame.bar)), `Home tab bar, visit ${visit}`).toBe(1)
  }
})

test('tapping Home again shows its cards from the first frame, and the tab still animates', async ({ page }) => {
  await homeThenSettings(page)
  await record(page)
  await navigateShell(page, '/settings')
  const away = await framesOf(page, false)
  expect(away.some(frame => frame.bar > 0 && frame.bar < 1)).toBe(true)
  await record(page)
  await tabBar(page).getByRole('button', { name: 'Home', exact: true }).tap()
  const back = await framesOf(page, true)
  expect(Math.min(...back.map(frame => frame.cards))).toBeGreaterThan(0)
  expect(Math.min(...back.map(frame => frame.card))).toBe(1)
  expect(Math.min(...back.map(frame => frame.list))).toBe(1)
})

test('what changed while away replaces what Home remembered', async ({ page }) => {
  await homeThenSettings(page)
  const before = await page.getByTestId('home-learning-card').count()
  await navigateShell(page, '/settings')
  await page.evaluate(() => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: (command: string, args?: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__
    const invoke = internals.invoke
    internals.invoke = async (command, args) => {
      const answer = await invoke(command, args)
      if (command !== 'list_courses') return answer
      return (answer as { title: string }[]).slice(0, -1).map((course, i) => i ? course : { ...course, title: 'Renamed while away' })
    }
  })
  await tabBar(page).getByRole('button', { name: 'Home', exact: true }).tap()
  await expect(page.getByTestId('home-learning-card').filter({ hasText: 'Renamed while away' })).toBeVisible()
  await expect(page.getByTestId('home-learning-card')).toHaveCount(before - 1)
})

test('a touch leaves no hover highlight on a card', async ({ page }) => {
  await homeThenSettings(page)
  expect(await page.evaluate(() => matchMedia('(hover: hover)').matches)).toBe(false)
  const card = page.getByTestId('home-learning-card').first()
  const look = () => card.evaluate(el => [getComputedStyle(el).borderTopColor, getComputedStyle(el.querySelector('h3')!).color])
  const rest = await look()
  await card.hover()
  await page.waitForTimeout(300)
  expect(await look()).toEqual(rest)
})
