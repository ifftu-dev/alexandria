import { expect, test, type Page } from '@playwright/test'
import { THEMES, navigateShell, openShell } from './appShellHelpers'

// Continue learning shows one started, unfinished course at a time, most
// recently opened first. A finished course, one never opened, and an older
// enrolment in the same course stay out. Arrows, arrow keys and a swipe move
// between courses; nothing moves on its own.

const PHONE = { width: 360, height: 780 }
const NARROW_PHONE = { width: 310, height: 700 }
const LANDSCAPE = { width: 844, height: 390 }
const DESKTOP = { width: 1280, height: 800 }

const panel = (page: Page) => page.getByTestId('home-widget-hero')
const card = (page: Page) => page.getByTestId('home-resume')
const position = (page: Page) => page.getByTestId('home-carousel-position')
const currentPath = (page: Page) =>
  page.evaluate(() => (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path())

async function openCarousel(page: Page, viewport: { width: number, height: number }, theme: 'light' | 'dark' = 'light', platform = 'macos') {
  await openShell(page, '/home', { viewport, theme, started: true, covers: true, motion: 'off', extra: `&resume&platform=${platform}` })
  await expect(position(page)).toHaveText('1 / 3')
}

async function expectSlide(page: Page, title: string, lesson: string, percent: string, active: string) {
  await expect(card(page).getByRole('heading', { level: 3 })).toHaveText(title)
  await expect(card(page).getByTestId('home-resume-meta')).toHaveText(`Resume lesson · ${lesson}`)
  await expect(card(page).getByTestId('cover-progress')).toBeVisible()
  await expect(card(page).locator('.resume-progress')).toContainText(percent)
  await expect(card(page)).toContainText(`Last active ${active}`)
}

/** Nothing in either Home panel spills past it, and the page does not scroll sideways. */
async function expectPanelsFit(page: Page) {
  for (const id of ['home-widget-hero', 'home-widget-skill_progress']) {
    const spills = await page.getByTestId(id).evaluate(root => {
      const box = root.getBoundingClientRect()
      return [...root.querySelectorAll('*')].filter(el => {
        const rect = el.getBoundingClientRect()
        return rect.width > 0 && (rect.right > box.right + 1 || rect.left < box.left - 1)
      }).map(el => el.outerHTML.slice(0, 80))
    })
    expect(spills, id).toEqual([])
  }
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(0)
}

/** A one-finger swipe on the card, from `fromX` by `dx` pixels. */
async function swipe(page: Page, fromX: number, dx: number) {
  await card(page).evaluate((element, { fromX, dx }) => {
    const y = element.getBoundingClientRect().top + 20
    const send = (type: string, x: number, active: boolean) => {
      const point = { clientX: x, clientY: y, identifier: 7 }
      const event = new Event(type, { bubbles: true })
      Object.defineProperty(event, 'touches', { value: active ? [point] : [] })
      Object.defineProperty(event, 'changedTouches', { value: [point] })
      element.dispatchEvent(event)
    }
    send('touchstart', fromX, true)
    send('touchend', fromX + dx, false)
  }, { fromX, dx })
}

for (const theme of THEMES) for (const [size, viewport, platform] of [
  ['desktop', DESKTOP, 'macos'], ['phone', PHONE, 'ios'], ['narrow phone', NARROW_PHONE, 'android'], ['landscape phone', LANDSCAPE, 'ios'],
] as const) {
  test(`Continue learning steps through every started course by recent activity (${size}, ${theme})`, async ({ page }, info) => {
    await openCarousel(page, viewport, theme, platform)
    await expectSlide(page, 'Graph search', 'Depth-first search', '50%', '12 minutes ago')
    await expect(page.locator('.resume-cover svg')).toBeVisible()
    const previous = panel(page).getByRole('button', { name: 'Previous course' })
    const next = panel(page).getByRole('button', { name: 'Next course' })
    await expect(previous).toBeDisabled()
    await expectPanelsFit(page)
    await panel(page).screenshot({ path: info.outputPath(`continue-${size.replace(' ', '-')}-${theme}.png`) })
    await page.screenshot({ path: info.outputPath(`home-${size.replace(' ', '-')}-${theme}.png`) })

    await next.click()
    await expect(position(page)).toHaveText('2 / 3')
    await expectSlide(page, 'Sorting algorithms', 'Insertion sort', '33%', '3 hours ago')
    await next.click()
    await expectSlide(page, 'Recursion in ten minutes', 'The base case', '0%', '3 days ago')
    await expect(position(page)).toHaveText('3 / 3')
    await expect(next).toBeDisabled()
    await expect(panel(page)).not.toContainText('Discrete mathematics')
    await expect(panel(page)).not.toContainText('Big-O in eight minutes')
  })
}

test('arrow keys move between courses, honour right-to-left layout and nothing autoplays', async ({ page }) => {
  await page.clock.install()
  await openCarousel(page, DESKTOP)
  const next = panel(page).getByRole('button', { name: 'Next course' })
  await next.focus()
  await page.keyboard.press('ArrowRight')
  await expect(position(page)).toHaveText('2 / 3')
  await page.keyboard.press('ArrowLeft')
  await expect(position(page)).toHaveText('1 / 3')
  await expect(panel(page).getByText('1 / 3 · Graph search')).toHaveAttribute('aria-live', 'polite')
  await page.clock.runFor(60_000)
  await expect(position(page)).toHaveText('1 / 3')

  await page.evaluate(() => { document.documentElement.dir = 'rtl' })
  await next.focus()
  await page.keyboard.press('ArrowLeft')
  await expect(position(page)).toHaveText('2 / 3')
})

test('a swipe changes course but a swipe from the screen edge is left to system navigation', async ({ page }) => {
  await openCarousel(page, PHONE, 'light', 'ios')
  await swipe(page, 240, -120)
  await expect(position(page)).toHaveText('2 / 3')
  await swipe(page, 120, 120)
  await expect(position(page)).toHaveText('1 / 3')
  // A short or mostly vertical move is a scroll, and an edge swipe is Back.
  await swipe(page, 240, -20)
  await swipe(page, 4, 140)
  await expect(position(page)).toHaveText('1 / 3')
})

test('Resume opens the lesson for the chosen course and Home reorders on return', async ({ page }) => {
  await openCarousel(page, DESKTOP)
  await panel(page).getByRole('button', { name: 'Next course' }).click()
  await expect(card(page).getByRole('heading', { level: 3 })).toHaveText('Sorting algorithms')
  await card(page).getByRole('link', { name: 'Resume course' }).click()
  await expect.poll(() => currentPath(page)).toMatch(/^\/learn\/course-sorting(?:\?|$)/)
  await expect(page.getByRole('heading', { name: 'Insertion sort' }).first()).toBeVisible()

  await navigateShell(page, '/home')
  await expect(position(page)).toHaveText('1 / 3')
  await expect(card(page).getByRole('heading', { level: 3 })).toHaveText('Sorting algorithms')
  await expect(card(page)).toContainText('Last active this minute')
})

test('with nothing started the panel keeps its next-step suggestion', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE, motion: 'off', extra: '&platform=ios' })
  await expect(panel(page).getByRole('heading', { name: 'Continue learning' })).toBeVisible()
  await expect(card(page)).toHaveCount(0)
  await expect(position(page)).toHaveCount(0)
  await expect(panel(page).getByRole('button')).toHaveCount(1)
  // The suggestion sits on the same solid highlight, its button inverted.
  const paint = await panel(page).evaluate(root => {
    const button = getComputedStyle(root.querySelector('button')!)
    const eyebrow = getComputedStyle(root.querySelector('.home-hero p')!)
    const { backgroundColor, color } = getComputedStyle(root)
    return { backgroundColor, color, eyebrow: eyebrow.color, button: [button.backgroundColor, button.color] }
  })
  expect(paint.backgroundColor).not.toBe('rgb(255, 255, 255)')
  expect(paint.eyebrow).toBe(paint.color)
  expect(paint.button).toEqual([paint.color, paint.backgroundColor])
})

// Beside an expanded Learning metrics panel on a wide desktop, Continue
// learning stacks up to three courses, paged in fixed groups of three.

const rows = (page: Page) => panel(page).getByTestId('home-resume')
const rowTitles = (page: Page) => rows(page).getByRole('heading', { level: 3 }).allTextContents()
const details = (page: Page) => page.getByTestId('home-widget-skill_progress').getByRole('button', { name: /details/i })

async function openStacked(page: Page, count: number, viewport = DESKTOP, theme: 'light' | 'dark' = 'light', platform = 'macos') {
  await openShell(page, '/home', { viewport, theme, started: true, covers: true, motion: 'off', extra: `&resume=${count}&platform=${platform}` })
  await details(page).click()
  await expect(page.locator('#home-metrics-details')).toBeVisible()
}

for (const theme of THEMES) {
  test(`expanded metrics stack three courses per page with their own Resume (${theme})`, async ({ page }, info) => {
    await openStacked(page, 6, DESKTOP, theme)
    await expect(position(page)).toHaveText('1–3 / 6')
    await expect.poll(() => rowTitles(page)).toEqual(['Graph search', 'Sorting algorithms', 'Recursion in ten minutes'])
    for (const [index, [lesson, percent, active, href]] of ([
      ['Depth-first search', '50%', '12 minutes ago', '/learn/course-graphs'],
      ['Insertion sort', '33%', '3 hours ago', '/learn/course-sorting'],
      ['The base case', '0%', '3 days ago', '/learn/tutorial-recursion'],
    ] as const).entries()) {
      const row = rows(page).nth(index)
      await expect(row.locator('.resume-cover svg')).toBeVisible()
      await expect(row.getByTestId('home-resume-meta')).toHaveText(`Resume lesson · ${lesson}`)
      await expect(row.locator('.resume-progress')).toContainText(percent)
      await expect(row).toContainText(`Last active ${active}`)
      const resume = row.getByRole('link', { name: 'Resume course' })
      await expect(resume).toHaveAttribute('href', new RegExp(`${href}$`))
      await expect(resume).toHaveAccessibleDescription((await row.getByRole('heading', { level: 3 }).textContent())!)
    }
    // Rows are split by a hairline, never a second panel.
    expect(await rows(page).nth(1).evaluate(el => getComputedStyle(el).borderTopWidth)).toBe('1px')
    expect(await rows(page).first().evaluate(el => getComputedStyle(el).borderTopWidth)).toBe('0px')
    await expect(panel(page)).toHaveClass(/highlight-fill/)
    // Both panels share the row and the stack fits inside its panel.
    const [hero, metrics] = await Promise.all([panel(page).boundingBox(), page.getByTestId('home-widget-skill_progress').boundingBox()])
    expect(Math.round(hero!.y)).toBe(Math.round(metrics!.y))
    const listBottom = await rows(page).last().evaluate(el => el.getBoundingClientRect().bottom)
    expect(listBottom).toBeLessThanOrEqual(hero!.y + hero!.height)
    await expectPanelsFit(page)
    await panel(page).screenshot({ path: info.outputPath(`stacked-${theme}.png`) })
    await page.screenshot({ path: info.outputPath(`home-stacked-${theme}.png`) })

    const previous = panel(page).getByRole('button', { name: 'Previous course' })
    const next = panel(page).getByRole('button', { name: 'Next course' })
    await expect(previous).toBeDisabled()
    await next.click()
    await expect(position(page)).toHaveText('4–6 / 6')
    await expect.poll(() => rowTitles(page)).toEqual(['Hash tables', 'Dynamic programming', 'Greedy choices'])
    await expect(next).toBeDisabled()
    await expect(panel(page).getByText('4–6 / 6 · Hash tables, Dynamic programming, Greedy choices')).toHaveAttribute('aria-live', 'polite')

    // Collapsing keeps the learner on the first course of the group they were on.
    await details(page).click()
    await expect(position(page)).toHaveText('4 / 6')
    await expect(rows(page)).toHaveCount(1)
    await expect(card(page).getByRole('heading', { level: 3 })).toHaveText('Hash tables')
    await details(page).click()
    await expect(position(page)).toHaveText('4–6 / 6')
  })
}

test('the last group shows only what is left, and arrow keys page groups in either direction', async ({ page }) => {
  await openStacked(page, 7)
  const next = panel(page).getByRole('button', { name: 'Next course' })
  await next.focus()
  await page.keyboard.press('ArrowRight')
  await expect(position(page)).toHaveText('4–6 / 7')
  await page.keyboard.press('ArrowRight')
  await expect(position(page)).toHaveText('7 / 7')
  await expect.poll(() => rowTitles(page)).toEqual(['Binary trees'])
  // The next arrow disabled itself; focus moved to the previous one.
  await expect(panel(page).getByRole('button', { name: 'Previous course' })).toBeFocused()
  await page.keyboard.press('ArrowLeft')
  await expect(position(page)).toHaveText('4–6 / 7')
  await page.evaluate(() => { document.documentElement.dir = 'rtl' })
  await page.keyboard.press('ArrowLeft')
  await expect(position(page)).toHaveText('7 / 7')
  await expectPanelsFit(page)
})

test('a swipe on the stack pages a whole group', async ({ page }) => {
  await openStacked(page, 6)
  const list = panel(page).locator('.resume-list')
  const swipeList = (fromX: number, dx: number) => list.evaluate((element, { fromX, dx }) => {
    const y = element.getBoundingClientRect().top + 20
    const send = (type: string, x: number, active: boolean) => {
      const point = { clientX: x, clientY: y, identifier: 3 }
      const event = new Event(type, { bubbles: true })
      Object.defineProperty(event, 'touches', { value: active ? [point] : [] })
      Object.defineProperty(event, 'changedTouches', { value: [point] })
      element.querySelector('.resume-cover')!.dispatchEvent(event)
    }
    send('touchstart', fromX, true)
    send('touchend', fromX + dx, false)
  }, { fromX, dx })
  const x = (await list.boundingBox())!.x + 60
  await swipeList(x + 120, -120)
  await expect(position(page)).toHaveText('4–6 / 6')
  await swipeList(x, 120)
  await expect(position(page)).toHaveText('1–3 / 6')
})

for (const [count, label, titles] of [
  [1, '1 / 1', ['Graph search']],
  [2, '1–2 / 2', ['Graph search', 'Sorting algorithms']],
  [3, '1–3 / 3', ['Graph search', 'Sorting algorithms', 'Recursion in ten minutes']],
] as const) {
  test(`with ${count} started course${count > 1 ? 's' : ''} the stack shows them all without arrows`, async ({ page }) => {
    await openStacked(page, count)
    await expect(position(page)).toHaveText(label)
    await expect.poll(() => rowTitles(page)).toEqual(titles)
    await expect(panel(page).getByRole('button', { name: /course$/ })).toHaveCount(0)
    await expectPanelsFit(page)
  })
}

test('with nothing started, expanded metrics leave the next-step suggestion alone', async ({ page }) => {
  await openStacked(page, 0)
  await expect(rows(page)).toHaveCount(0)
  await expect(position(page)).toHaveCount(0)
  await expect(panel(page).locator('.home-hero')).toBeVisible()
})

test('Resume in a stacked row opens that exact course', async ({ page }) => {
  await openStacked(page, 6)
  await rows(page).nth(2).getByRole('link', { name: 'Resume course' }).click()
  await expect.poll(() => currentPath(page)).toMatch(/^\/learn\/tutorial-recursion(?:\?|$)/)
})

test('narrowing the window below the paired layout returns to the carousel and widening restores the stack', async ({ page }) => {
  await openStacked(page, 6)
  await panel(page).getByRole('button', { name: 'Next course' }).click()
  await expect(position(page)).toHaveText('4–6 / 6')
  await page.setViewportSize({ width: 740, height: 800 })
  await expect(position(page)).toHaveText('4 / 6')
  await expect(rows(page)).toHaveCount(1)
  await expectPanelsFit(page)
  await page.setViewportSize(DESKTOP)
  await expect(position(page)).toHaveText('4–6 / 6')
  // A short window drops the pairing too.
  await page.setViewportSize({ width: 1280, height: 480 })
  await expect(position(page)).toHaveText('4 / 6')
})

for (const [size, viewport] of [['phone', PHONE], ['landscape phone', LANDSCAPE]] as const) {
  test(`${size} keeps the one-course carousel with metrics expanded`, async ({ page }, info) => {
    await openStacked(page, 6, viewport, 'light', 'ios')
    await expect(position(page)).toHaveText('1 / 6')
    await expect(rows(page)).toHaveCount(1)
    await expectPanelsFit(page)
    await page.screenshot({ path: info.outputPath(`expanded-${size.replace(' ', '-')}.png`) })
  })
}
