import { expect, test, type Locator, type Page } from '@playwright/test'
import { PHONES, THEMES, box, horizontalOverflow, openShell, type Box } from './appShellHelpers'

// The Settings hub on a phone: tier and filter controls scroll with the list,
// every hub control is a full touch target, and each favourite toggle names
// what it pins and whether it is pinned.

const list = (page: Page) => page.getByRole('navigation', { name: 'Settings' })
const tiers = (page: Page) => page.getByRole('group', { name: 'Detail level' })
const favoritesFilter = (page: Page) => page.getByRole('button', { name: 'Favorites', exact: true })
const changedFilter = (page: Page) => page.getByRole('button', { name: /^Changed \(\d+\)$/ })

async function boxes(targets: Locator[]) {
  const out: Box[] = []
  for (const target of targets) {
    await expect(target).toBeVisible()
    out.push((await box(target))!)
  }
  return out
}

function expectTouchTargets(rects: Box[], width: number) {
  for (const rect of rects) {
    expect(rect.width).toBeGreaterThanOrEqual(44)
    expect(rect.height).toBeGreaterThanOrEqual(44)
    expect(rect.left).toBeGreaterThanOrEqual(0)
    expect(rect.right).toBeLessThanOrEqual(width)
  }
  for (let a = 0; a < rects.length; a++) {
    for (let b = a + 1; b < rects.length; b++) {
      const [one, two] = [rects[a]!, rects[b]!]
      const overlap = one.left < two.right - 0.5 && two.left < one.right - 0.5 && one.top < two.bottom - 0.5 && two.top < one.bottom - 0.5
      expect(overlap, `targets ${a} and ${b} overlap`).toBe(false)
    }
  }
}

for (const viewport of PHONES) {
  for (const theme of THEMES) {
    test(`phone Settings hub controls are touch targets that scroll with the list (${viewport.width}, ${theme})`, async ({ page }) => {
      await openShell(page, '/settings', { viewport, theme })
      const search = page.getByRole('searchbox', { name: 'Search settings' })
      const tierButtons = await tiers(page).getByRole('button').all()
      expect(tierButtons).toHaveLength(3)
      for (const [index, button] of tierButtons.entries()) await expect(button).toHaveAttribute('aria-pressed', String(index === 0))
      await expect(favoritesFilter(page)).toHaveAttribute('aria-pressed', 'false')
      const stars = await list(page).getByRole('button', { name: /^Add to favorites / }).all()
      expect(stars.length).toBeGreaterThan(0)
      expectTouchTargets(await boxes([...tierButtons, favoritesFilter(page), changedFilter(page), ...stars]), viewport.width)
      expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })

      // Scrolling the list takes the filters with it; search stays pinned.
      const searchTop = (await box(search))!.top
      const scroller = page.locator('[data-settings-list]')
      await scroller.evaluate(el => { el.style.paddingBottom = '100vh'; el.scrollTo(0, 200) })
      await expect(tiers(page)).not.toBeInViewport()
      await expect(search).toBeInViewport()
      expect((await box(search))!.top).toBe(searchTop)
    })
  }
}

test('each section favourite names its section and reports whether it is pinned', async ({ page }) => {
  await openShell(page, '/settings', { viewport: PHONES[0] })
  const star = list(page).getByRole('button', { name: 'Add to favorites Security & Privacy', exact: true })
  await expect(star).toHaveAttribute('aria-pressed', 'false')
  await expect(list(page).getByRole('button', { name: 'Add to favorites Account', exact: true })).toHaveCount(1)
  await star.click()
  await expect(star).toHaveAttribute('aria-pressed', 'true')

  // From the keyboard: the favourite follows its section in tab order and toggles with Space.
  await list(page).getByRole('button', { name: /^Security & Privacy/ }).focus()
  await page.keyboard.press('Tab')
  await expect(star).toBeFocused()
  await page.keyboard.press('Space')
  await expect(star).toHaveAttribute('aria-pressed', 'false')
  await page.keyboard.press('Space')
  await expect(star).toHaveAttribute('aria-pressed', 'true')

  await favoritesFilter(page).click()
  await expect(favoritesFilter(page)).toHaveAttribute('aria-pressed', 'true')
  await expect(list(page).getByRole('button', { name: /^Security & Privacy/ })).toBeVisible()
  await expect(list(page).getByRole('button', { name: /^Account/ })).toHaveCount(0)
})

test('setting favourites in the full settings list name their setting and are phone touch targets', async ({ page }) => {
  const viewport = PHONES[1]
  await openShell(page, '/settings', { viewport })
  await changedFilter(page).click()
  const panelTiers = page.getByRole('main').getByRole('group', { name: 'Detail level' })
  await expect(panelTiers).toBeVisible()
  // The section settles in with a short scale; measure it at rest.
  await expect.poll(() => page.evaluate(() => document.getAnimations().filter(a => a.playState === 'running').length)).toBe(0)
  const panelFilters = [
    ...await panelTiers.getByRole('button').all(),
    page.getByRole('main').getByRole('button', { name: 'Favorites', exact: true }),
    page.getByRole('main').getByRole('button', { name: /^Changed \(\d+\)$/ }),
  ]
  expectTouchTargets(await boxes(panelFilters), viewport.width)
  await panelTiers.getByRole('button', { name: 'All', exact: true }).click()
  await expect(panelTiers.getByRole('button', { name: 'All', exact: true })).toHaveAttribute('aria-pressed', 'true')

  const row = page.locator('[data-testid^="setting-row-"]').first()
  const label = (await row.locator('label').first().textContent())!.trim()
  const star = row.getByRole('button', { name: `Add to favorites ${label}`, exact: true })
  await expect(star).toHaveAttribute('aria-pressed', 'false')
  const [rect] = await boxes([star])
  expectTouchTargets([rect!], viewport.width)
  await star.click()
  await expect(star).toHaveAttribute('aria-pressed', 'true')
  expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
})

test('desktop keeps the hub filters pinned above the section list with no gap', async ({ page }) => {
  await openShell(page, '/settings/account', { viewport: { width: 1280, height: 600 } })
  const search = (await box(page.getByRole('searchbox', { name: 'Search settings' })))!
  const group = (await box(tiers(page)))!
  const filters = (await box(favoritesFilter(page)))!
  const nav = (await box(list(page)))!
  expect(group.top).toBeGreaterThan(search.bottom)
  expect(filters.top).toBeGreaterThan(group.bottom)
  // The hub's own bottom padding is the only space before the list.
  expect(nav.top - filters.bottom).toBeLessThanOrEqual(13)
  await list(page).evaluate(el => { el.style.paddingBottom = '100vh'; el.scrollTo(0, 200) })
  await expect(tiers(page)).toBeInViewport()
})
