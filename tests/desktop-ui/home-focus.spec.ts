import { expect, test, type Page } from '@playwright/test'
import { THEMES, box, openShell } from './appShellHelpers'

// Home narrows Continue learning to one goal, and its focus switch hides the
// rest of the dashboard in place. In the fixture every course teaches the
// algorithms goal's skill and none teaches the recursion goal's.

const PHONE = { width: 360, height: 780 }
const NARROW_PHONE = { width: 310, height: 700 }
const DESKTOP = { width: 1280, height: 800 }

const switcher = (page: Page) => page.getByTestId('home-goal-switcher')
const focus = (page: Page) => page.getByTestId('home-focus')
const hero = (page: Page) => page.getByTestId('home-widget-hero')
const others = (page: Page) => page.locator('[data-testid^="home-widget-"]:not([data-testid="home-widget-hero"]):not([data-testid="home-widget-interviews"])')
const path = (page: Page) =>
  page.evaluate(() => (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path())
const overflow = (page: Page) =>
  page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)

const open = (page: Page, viewport: { width: number, height: number }, platform: string, extra: Parameters<typeof openShell>[2] = {}) =>
  openShell(page, '/home', { viewport, started: true, covers: true, motion: 'off', ...extra, extra: `&resume&platform=${platform}` })

for (const theme of THEMES) for (const [size, viewport, platform] of [
  ['desktop', DESKTOP, 'macos'], ['phone', PHONE, 'ios'], ['narrow phone', NARROW_PHONE, 'android'],
] as const) {
  const mobile = platform !== 'macos'
  const goalControl = (page: Page) => mobile ? page.getByTestId('home-goal-trigger') : switcher(page)
  const openGoals = async (page: Page) => {
    if (mobile) await goalControl(page).click()
    await expect(switcher(page)).toBeVisible()
  }
  const shot = `${size.replace(' ', '-')}-${theme}.png`

  test(`goal switching fits and keeps full touch targets (${size}, ${theme})`, async ({ page }, info) => {
    await open(page, viewport, platform, { theme })
    await expect(goalControl(page)).toBeVisible()
    await page.screenshot({ path: info.outputPath(`home-${shot}`) })
    expect((await box(focus(page)))!.height).toBeGreaterThanOrEqual(44)
    const entry = (await box(focus(page)))!
    expect(entry.right).toBeLessThanOrEqual(viewport.width)
    if (mobile) {
      const goal = (await box(goalControl(page)))!
      expect(goal.height).toBeGreaterThanOrEqual(44)
      expect(goal.right).toBeLessThanOrEqual(entry.left)
    } else expect(entry.bottom).toBeLessThanOrEqual((await box(switcher(page)))!.top)
    const greeting = (await box(page.getByRole('heading', { level: 1 })))!
    expect(entry.top >= greeting.bottom || entry.left >= greeting.right).toBe(true)

    await openGoals(page)
    for (const button of await switcher(page).getByRole('button').all()) {
      expect((await box(button))!.height).toBeGreaterThanOrEqual(44)
    }
    await page.getByTestId('home-goal-goal-recursion').click()
    await expect(page.getByTestId('home-resume')).toHaveCount(0)
    await expect(hero(page)).toContainText('Recursive thinking')
    expect(await overflow(page)).toBeLessThanOrEqual(0)

    // The panel leads to the path, so no second path link repeats it.
    await expect(page.getByTestId('home-goal-path')).toHaveCount(0)
    await hero(page).getByRole('button', { name: 'View path' }).click()
    await expect(page.getByRole('dialog', { name: 'Recursive thinking' })).toBeVisible()
    await page.keyboard.press('Escape')
    await openGoals(page)
    await page.getByTestId('home-goal-goal-algorithms').click()
    await page.getByTestId('home-goal-path').click()
    await expect(page.getByRole('dialog', { name: 'Algorithms foundations' })).toBeVisible()
    await page.keyboard.press('Escape')
    await openGoals(page)
    await page.getByTestId('home-goal-all').click()
    await expect(page.getByTestId('home-resume')).toHaveCount(1)
  })

  test(`focus simplifies Home in place and gives it all back (${size}, ${theme})`, async ({ page }, info) => {
    await open(page, viewport, platform, { theme })
    await expect(focus(page)).toHaveAttribute('aria-checked', 'false')
    await expect(others(page).first()).toBeAttached()
    const sections = () => page.locator('[data-testid^="home-widget-"]').evaluateAll(all => all.map(el => el.getAttribute('data-testid')))
    const before = await sections()
    await focus(page).click()
    await expect(page.getByRole('switch', { name: 'Focus on learning' })).toHaveAttribute('aria-checked', 'true')
    await expect(others(page)).toHaveCount(0)
    await expect(goalControl(page)).toBeVisible()
    await expect(hero(page)).toBeInViewport()
    const resume = page.getByTestId('home-resume').getByRole('link')
    if (size === 'narrow phone') await resume.scrollIntoViewIfNeeded()
    await expect(resume).toBeInViewport({ ratio: 0.95 })
    expect(await path(page)).toBe('/home')
    expect(await overflow(page)).toBeLessThanOrEqual(0)
    await page.screenshot({ path: info.outputPath(`focused-${shot}`) })
    await focus(page).click()
    await expect(focus(page)).toHaveAttribute('aria-checked', 'false')
    expect(await sections()).toEqual(before)
  })
}

test('Resume opens the last lesson in the ordinary player, and Back finds Home still focused', async ({ page }) => {
  await open(page, DESKTOP, 'macos')
  await focus(page).focus()
  await page.keyboard.press('Space')
  await expect(focus(page)).toHaveAttribute('aria-checked', 'true')
  await page.getByTestId('home-goal-goal-algorithms').click()
  await hero(page).getByRole('button', { name: 'Next course' }).click()
  await page.getByTestId('home-resume').getByRole('link').click()
  await expect.poll(() => path(page)).toMatch(/^\/learn\/course-sorting/)
  await expect(page.getByRole('heading', { name: 'Insertion sort' }).first()).toBeVisible()
  // Home's focus is not the reader's: the lesson list is still there.
  await expect(page.locator('[data-player-sidebar]')).toBeVisible()
  await page.goBack()
  await expect.poll(() => path(page)).toBe('/home')
  await expect(focus(page)).toHaveAttribute('aria-checked', 'true')
  await expect(page.getByTestId('home-goal-goal-algorithms')).toHaveAttribute('aria-pressed', 'true')
  await focus(page).focus()
  await page.keyboard.press('Enter')
  await expect(others(page).first()).toBeAttached()
})

test('arrow keys follow right-to-left goals', async ({ page }, info) => {
  await open(page, DESKTOP, 'macos', { locale: 'ur' })
  await page.getByTestId('home-goal-all').focus()
  await page.keyboard.press('ArrowLeft')
  await expect(page.getByTestId('home-goal-goal-algorithms')).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(page.getByTestId('home-goal-goal-algorithms')).toHaveAttribute('aria-pressed', 'true')
  await focus(page).click()
  await page.screenshot({ path: info.outputPath('focused-urdu.png') })
})
