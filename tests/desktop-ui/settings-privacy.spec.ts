import { expect, test, type Page } from '@playwright/test'

// Settings → Security → Privacy: the search history switch and Clear search
// history, over a stubbed store (`searchHistoryBackend.ts`).

type Stored = 'some' | 'none'
type Fixture = { searchHistoryFixture: ReturnType<typeof import('./searchHistoryBackend').withSearchHistory> }

/** The real app shell at `path`, over a store holding some rows or none. */
async function open(page: Page, stored: Stored, { theme = 'light', path = '/settings/security' } = {}) {
  await page.goto(`/tests/desktop-ui/?screen=main-app&history=${stored}&theme=${theme}&path=${encodeURIComponent(path)}`)
  const ready = path.startsWith('/settings/security') ? privacy(page) : page.getByRole('searchbox', { name: 'Search settings' })
  await expect(ready).toBeVisible({ timeout: 20_000 })
  await expect.poll(() => location(page)).toBe(path)
}
const location = (page: Page) => page.evaluate(() => window.location.hash.slice(1))
const stored = (page: Page) => page.evaluate(async () => {
  const rows = await (window as unknown as Fixture).searchHistoryFixture.list()
  return rows.searches.length + rows.items.length
})
const remember = (page: Page) => page.getByRole('switch', { name: 'Remember recent searches' })
const privacy = (page: Page) => page.getByRole('heading', { name: 'Privacy', exact: true, level: 4 })

test('turning remembering off with searches stored asks once, then keeps nothing', async ({ page }) => {
  await open(page, 'some')
  await expect(page.getByText('3 saved searches')).toBeVisible()
  await remember(page).click()
  const dialog = page.getByRole('dialog', { name: 'Stop remembering searches?' })
  await expect(dialog).toBeVisible()
  await dialog.getByRole('button', { name: 'Turn off' }).click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(remember(page)).toHaveAttribute('aria-checked', 'false')
  await expect(page.getByText('0 saved searches')).toBeVisible()
  expect(await stored(page)).toBe(0)

  // Back on, it starts empty and turns off again without asking.
  await remember(page).click()
  await expect(remember(page)).toHaveAttribute('aria-checked', 'true')
  expect(await stored(page)).toBe(0)
  await remember(page).click()
  await expect(remember(page)).toHaveAttribute('aria-checked', 'false')
  await expect(page.getByRole('dialog')).toHaveCount(0)
})

test('turning remembering off asks about searches saved after Settings opened', async ({ page }) => {
  await open(page, 'none')
  await expect.poll(() => page.evaluate(() => (window as unknown as Fixture).searchHistoryFixture.calls)).toContain('search_history_list')
  await page.evaluate(() => {
    (window as unknown as Fixture).searchHistoryFixture.store.searches.push({
      id: 'late-search', surface: 'omni', query: 'graph theory', used_at: Date.now(),
    })
  })
  await remember(page).click()
  const dialog = page.getByRole('dialog', { name: 'Stop remembering searches?' })
  await expect(dialog).toBeVisible()
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(remember(page)).toHaveAttribute('aria-checked', 'true')
  await expect(page.getByText('1 saved search', { exact: true })).toBeVisible()
  expect(await stored(page)).toBe(1)
})

test('cancelling keeps the switch on and the searches kept', async ({ page }) => {
  await open(page, 'some')
  await remember(page).click()
  const dialog = page.getByRole('dialog', { name: 'Stop remembering searches?' })
  await dialog.getByRole('button', { name: 'Cancel' }).click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(remember(page)).toHaveAttribute('aria-checked', 'true')
  await expect(page.getByText('3 saved searches')).toBeVisible()
  expect(await stored(page)).toBe(4)
})

test('with nothing stored, turning remembering off does not ask', async ({ page }) => {
  await open(page, 'none')
  await expect(page.getByText('0 saved searches')).toBeVisible()
  await remember(page).click()
  await expect(remember(page)).toHaveAttribute('aria-checked', 'false')
  await expect(page.getByRole('dialog')).toHaveCount(0)
})

test('Clear search history shows the count, asks, and shows zero afterwards', async ({ page }) => {
  await open(page, 'some')
  await expect(page.getByText('3 saved searches')).toBeVisible()
  await page.getByRole('button', { name: 'Clear search history' }).click()
  const dialog = page.getByRole('dialog', { name: 'Clear search history?' })
  await expect(dialog).toBeVisible()
  await dialog.getByRole('button', { name: 'Clear', exact: true }).click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(page.getByText('0 saved searches')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Clear search history' })).toBeDisabled()
  await expect(remember(page)).toHaveAttribute('aria-checked', 'true')
  expect(await stored(page)).toBe(0)
  expect(await page.evaluate(() => (window as unknown as Fixture).searchHistoryFixture.calls)).toContain('search_history_clear')
})

test('the group says where history lives, in the spec\'s words', async ({ page }) => {
  await open(page, 'none')
  await expect(page.getByText('Kept on this device. Never synced, never shown to a guardian, never read by chat.', { exact: true })).toBeVisible()
  await expect(page.getByText('Nothing is saved during an assessment. Searches older than 90 days are removed.', { exact: true })).toBeVisible()
})

for (const query of ['search history', 'recent searches']) {
  test(`searching Settings for "${query}" opens Security at the search history controls`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 500 })
    await open(page, 'some', { path: '/settings/account' })
    await page.getByRole('searchbox', { name: 'Search settings' }).fill(query)
    // One section matches; its favourite toggle and any matching single
    // settings are listed after it.
    const nav = page.getByRole('navigation', { name: 'Settings' })
    const sections = nav.getByRole('button', { name: /^(Account|Security & Privacy|Personalization|System|Plugins|My Guardian|All settings|Integrity|Organisations|Assistant access)\b/ })
    await expect(sections).toHaveCount(1)
    await expect(sections).toHaveAccessibleName(/^Security & Privacy/)
    await sections.click()
    await expect.poll(() => location(page)).toBe('/settings/security?group=search-history')
    await expect(remember(page)).toBeInViewport()
    await expect(page.getByRole('button', { name: 'Clear search history' })).toBeInViewport()
  })
}

test('pressing Enter in the search opens the search history controls too', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await open(page, 'some', { path: '/settings' })
  await page.getByRole('searchbox', { name: 'Search settings' }).fill('clear search')
  await page.getByRole('searchbox', { name: 'Search settings' }).press('Enter')
  await expect.poll(() => location(page)).toBe('/settings/security?group=search-history')
  await expect(remember(page)).toBeInViewport()
})

test('searching for a disclosure term still opens the Privacy group', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 500 })
  await open(page, 'some', { path: '/settings/account' })
  await page.getByRole('searchbox', { name: 'Search settings' }).fill('public profile')
  await page.getByRole('searchbox', { name: 'Search settings' }).press('Enter')
  await expect.poll(() => location(page)).toBe('/settings/security?group=privacy')
  await expect(privacy(page)).toBeInViewport()
})

const SIZES = [{ width: 390, height: 844 }, { width: 360, height: 800 }, { width: 1280, height: 800 }]
for (const theme of ['light', 'dark'] as const) {
  for (const size of SIZES) {
    test(`the Privacy group fits ${size.width}×${size.height} in ${theme}`, async ({ page }) => {
      await page.setViewportSize(size)
      await open(page, 'some', { theme, path: '/settings/security?group=privacy' })
      await expect(privacy(page)).toBeInViewport()
      const group = page.locator('[data-settings-group="privacy"]')
      const box = (await group.boundingBox())!
      expect(box.x).toBeGreaterThanOrEqual(0)
      expect(box.x + box.width).toBeLessThanOrEqual(size.width)
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(size.width)
      // The switch and the button keep touch-sized targets on a phone.
      const clear = (await page.getByRole('button', { name: 'Clear search history' }).boundingBox())!
      expect(clear.x + clear.width).toBeLessThanOrEqual(box.x + box.width)
      if (size.width < 700) expect(clear.height).toBeGreaterThanOrEqual(44)

      await page.screenshot({ path: test.info().outputPath(`settings-privacy-group-${size.width}-${theme}.png`) })

      // The question stands off the page: a sheet inset from the edges on a
      // phone, a centred card on a desktop.
      await page.getByRole('button', { name: 'Clear search history' }).click()
      const dialog = page.getByRole('dialog', { name: 'Clear search history?' })
      await expect(dialog).toBeVisible()
      await page.waitForTimeout(400) // let the entrance finish
      const card = (await dialog.boundingBox())!
      expect(card.x).toBeGreaterThanOrEqual(12)
      expect(card.x + card.width).toBeLessThanOrEqual(size.width - 12)
      expect(size.height - (card.y + card.height)).toBeGreaterThanOrEqual(12)
      await page.screenshot({ path: test.info().outputPath(`settings-privacy-dialog-${size.width}-${theme}.png`) })
    })
  }
}
