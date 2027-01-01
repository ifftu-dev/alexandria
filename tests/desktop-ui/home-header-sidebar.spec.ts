import { expect, test } from '@playwright/test'
import { appTopBar, desktopSidebar, navigateShell, openShell, THEMES } from './appShellHelpers'

for (const theme of THEMES) {
  for (const height of [860, 700]) {
    test(`sidebar pins an open skill graph below a scrolling nav at ${height}px tall, ${theme}`, async ({ page }) => {
      await openShell(page, '/home', { theme, viewport: { width: 1280, height } })
      const sidebar = desktopSidebar(page)
      const pinned = sidebar.locator('.sb-pinned')
      const graph = sidebar.locator('#sb-skill-graph')
      const fold = page.getByTestId('sidebar-skill-graph-fold')
      await expect(graph).toBeVisible()
      await expect(fold).toHaveAttribute('aria-expanded', 'true')
      const canvas = graph.locator('.web-graph')
      await expect(canvas).toBeVisible()
      const canvasBox = (await canvas.boundingBox())!
      const pinnedBox = (await pinned.boundingBox())!
      expect(canvasBox.x).toBeCloseTo(pinnedBox.x, 0)
      expect(canvasBox.width).toBeCloseTo(pinnedBox.width, 0)
      await expect(pinned.getByText('Skill Graph', { exact: true })).toHaveCount(0)
      // Nothing in the sidebar is cut off: the pinned block ends inside it.
      const side = (await sidebar.boundingBox())!
      const block = (await pinned.boundingBox())!
      expect(block.y + block.height).toBeLessThanOrEqual(side.y + side.height + 0.5)
      const nav = sidebar.locator('nav').first()
      const navBox = (await nav.boundingBox())!
      expect(navBox.y + navBox.height).toBeLessThanOrEqual(block.y + 0.5)
      // The graph shrinks on short windows.
      const graphHeight = (await graph.boundingBox())!.height
      if (height < 780) expect(graphHeight).toBeLessThan(260)
      await fold.click()
      await expect(fold).toHaveAttribute('aria-expanded', 'false')
      await expect(graph).toBeHidden()
      await fold.click()
      await expect(graph).toBeVisible()
    })
  }
}

for (const [width, theme] of [[360, 'light'], [1280, 'dark']] as const) {
  test(`Home header has New and a gear for Customize Home at ${width}px ${theme}`, async ({ page }) => {
    await openShell(page, '/home', { theme, viewport: { width, height: 800 } })
    await expect(page.getByTestId('quick-actions')).toBeVisible()
    await expect(page.getByRole('link', { name: 'Get help' })).toHaveCount(0)
    const gear = page.getByTestId('home-customize-btn')
    await expect(gear).toHaveAccessibleName('Customize Home')
    await gear.click()
    await expect(page.getByRole('dialog')).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBe(0)
  })

  test(`help sits in the top bar on desktop and in the profile menu at ${width}px ${theme}`, async ({ page }) => {
    await openShell(page, '/home', { theme, viewport: { width, height: 800 } })
    const topHelp = page.getByTestId('topbar-help')
    if (width < 768) await expect(topHelp).toBeHidden()
    else await expect(topHelp).toBeVisible()
    await page.getByRole('button', { name: /Account menu for/ }).click()
    await page.getByTestId('menu-help').click()
    await expect.poll(() => page.evaluate(() => (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path())).toBe('/safety/help')
  })
}

test('phone instructor Home is a root tab without a back arrow', async ({ page }) => {
  await openShell(page, '/instructor', { instructor: true, viewport: { width: 360, height: 800 } })
  await expect(appTopBar(page).getByRole('button', { name: 'Go back', exact: true })).toHaveCount(0)
  await openShell(page, '/home', { viewport: { width: 360, height: 800 } })
  await expect(appTopBar(page).getByRole('button', { name: 'Go back', exact: true })).toHaveCount(0)
  await openShell(page, '/settings', { viewport: { width: 360, height: 800 } })
  await expect(appTopBar(page).getByRole('button', { name: 'Go back', exact: true })).toBeVisible()
})

test('Tutoring and Classes tint only the sidebar icon on hover and selection', async ({ page }) => {
  await openShell(page, '/instructor', { instructor: true, viewport: { width: 1280, height: 860 } })
  const sidebar = desktopSidebar(page)
  for (const [name, path] of [['Tutoring', '/tutoring'], ['Classes', '/classrooms']] as const) {
    const item = sidebar.locator('.sb-item').getByText(name, { exact: true }).locator('..')
    const icon = item.locator('.sb-icon')
    const transparent = 'rgba(0, 0, 0, 0)'
    await expect(icon).toHaveCSS('background-color', transparent)
    await item.hover()
    await expect(icon).not.toHaveCSS('background-color', transparent)
    await expect(item).toHaveCSS('background-color', transparent)
    await navigateShell(page, path)
    await page.mouse.move(600, 100)
    await expect(item).toHaveAttribute('aria-current', 'page')
    await expect(icon).not.toHaveCSS('background-color', transparent)
    await expect(item).toHaveCSS('background-color', transparent)
  }
})

test('Home metrics show localized labels and tooltips in narrow and wide layouts', async ({ page }) => {
  await openShell(page, '/home', { locale: 'fr', viewport: { width: 360, height: 800 } })
  const stats = page.getByTestId('home-widget-skill_progress')
  await expect(stats.getByText('Compétences acquises', { exact: true })).toBeVisible()
  await stats.getByRole('button', { name: 'Détails' }).click()
  const cards = stats.locator('.stat-card')
  await expect(cards).toHaveCount(2)
  await expect(stats.getByText("Impact de l’enseignement", { exact: true })).toBeVisible()
  await expect(stats).not.toContainText('dashboard.home.stats.')
  const panel = (await stats.boundingBox())!
  for (const index of [0, 1]) {
    const card = (await cards.nth(index).boundingBox())!
    expect(card.x).toBeGreaterThanOrEqual(panel.x)
    expect(card.x + card.width).toBeLessThanOrEqual(panel.x + panel.width)
  }
  await cards.nth(1).locator('.infotip-trigger').click()
  const tooltip = page.getByRole('tooltip').filter({ visible: true })
  await expect(tooltip).toBeVisible()
  await expect(tooltip).toHaveText('La somme des scores de réputation liés à votre enseignement.')
  await page.setViewportSize({ width: 1280, height: 860 })
  await expect.poll(async () => (await cards.nth(0).boundingBox())!.y - (await cards.nth(1).boundingBox())!.y).toBe(0)
})
