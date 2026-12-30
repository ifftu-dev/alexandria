import { test, expect, type Page } from '@playwright/test'
import { navigateShell } from './appShellHelpers'

const seenSetting = (page: Page) => page.evaluate(() =>
  JSON.parse(sessionStorage.getItem('alexandria-fixture-settings') ?? '{}')['ui.tour_seen'])

const open = async (page: Page, query: string, width: number, height: number, theme: 'light' | 'dark' = 'light') => {
  await page.setViewportSize({ width, height })
  await page.emulateMedia({ colorScheme: theme })
  await page.goto(`/tests/desktop-ui/?screen=app-layout&call=off&persistSettings=1&tour=1&covers&started&theme=${theme}${query}`)
}

/** A later, previously unseen mode retains its nonblocking invitation. */
async function takeTour(page: Page) {
  await expect(page.getByTestId('tour-offer')).toBeVisible()
  await expect(page.getByTestId('tour-layer')).toHaveCount(0)
  await page.getByTestId('tour-offer-start').click()
}

/** The spotlight card sits inside the viewport and next to (not over) its target. */
async function expectCardInView(page: Page, width: number) {
  const card = page.getByTestId('tour-card')
  await expect(card).toBeVisible()
  const box = (await card.boundingBox())!
  expect(box.x).toBeGreaterThanOrEqual(0)
  expect(box.x + box.width).toBeLessThanOrEqual(width + 0.5)
}

for (const [width, height, theme] of [[360, 800, 'light'], [1280, 860, 'dark']] as const) {
  test(`learner tour chosen at first login, concepts, then replay at ${width}px ${theme}`, async ({ page }) => {
    await open(page, '&path=/tutoring', width, height, theme)
    const card = page.getByTestId('tour-card')
    await expect(page.getByTestId('tour-chooser')).toBeVisible()
    await page.getByTestId('tour-start-learner').click()
    const total = width === 360 ? 10 : 8
    await expect(card).toContainText('1 of ' + total)
    await expect(card).toContainText('Pick up where you left off')
    await expect.poll(() => page.evaluate(() => (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path())).toBe('/home')
    await expectCardInView(page, width)
    for (let stop = 2; stop < total; stop++) {
      await page.getByTestId('tour-next').click()
      await expect(card).toContainText(`${stop} of ${total}`)
      if (stop === 2) await expect(card).toContainText('Workspaces')
      await expectCardInView(page, width)
    }
    await page.getByTestId('tour-back').click()
    await expect(card).toContainText(`${total - 2} of ${total}`)
    await page.keyboard.press('ArrowRight')
    await expect(card).toContainText(`${total - 1} of ${total}`)
    await expect(card.getByTestId('presence-tour-panel')).toBeVisible()
    await page.getByTestId('tour-next').click()
    const concepts = page.getByTestId('tour-concepts')
    await expect(concepts).toContainText('Your credentials are yours')
    await expect(concepts).toContainText('Classmates connect directly')
    await expect(concepts).toContainText('Skills form a graph')
    await expect(page.getByRole('dialog').filter({ has: concepts })).toContainText('Back up from Settings')
    expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBe(0)
    await page.getByTestId('tour-done').click()
    await expect(page.getByTestId('tour-layer')).toHaveCount(0)
    await expect.poll(() => seenSetting(page)).toBe('["learner"]')

    await page.reload()
    await expect(page.getByRole('button', { name: /Account menu for/ })).toBeVisible()
    await page.waitForTimeout(1500)
    await expect(page.getByTestId('tour-layer')).toHaveCount(0)
    await expect(page.getByTestId('tour-offer')).toHaveCount(0)

    // Replay from the profile menu, close with Esc.
    await page.getByRole('button', { name: /Account menu for/ }).click()
    await page.getByRole('button', { name: 'More tools' }).click()
    await page.getByRole('button', { name: 'How Alexandria works' }).click()
    await expect(card).toContainText('1 of ' + total)
    await page.keyboard.press('Escape')
    await expect(page.getByTestId('tour-layer')).toHaveCount(0)

    // Replay from Help.
    await navigateShell(page, '/safety/help')
    await page.getByRole('main').getByRole('button', { name: 'How Alexandria works' }).click()
    await expect(card).toContainText('1 of ' + total)
    await page.getByTestId('tour-skip').click()
    await expect(page.getByTestId('tour-layer')).toHaveCount(0)
  })
}

for (const [width, height] of [[360, 800], [1280, 860]] as const) {
  test(`instructor tour is offered the first time in Instructor mode at ${width}px`, async ({ page }) => {
    await open(page, '&mode=instructor&tourSeen=learner&path=/instructor', width, height)
    const card = page.getByTestId('tour-card')
    await takeTour(page)
    await expect(card).toContainText('Start something new')
    await expect(card).toContainText('1 of 6')
    await expectCardInView(page, width)
    await page.getByTestId('tour-skip').click()
    await expect.poll(() => seenSetting(page)).toBe('["learner","instructor"]')
  })

  test(`guardian tour shows children, planner, alerts and the switch at ${width}px`, async ({ page }) => {
    await open(page, '&mode=guardian&tourSeen=learner&path=/guardian', width, height)
    const card = page.getByTestId('tour-card')
    await takeTour(page)
    await expect(card).toContainText('My children')
    const titles = ['My children']
    for (;;) {
      const next = page.getByTestId('tour-next')
      if (!await card.isVisible()) break
      await next.click()
      if (await page.getByTestId('tour-concepts').isVisible()) break
      titles.push((await card.locator('h2, h3').first().textContent())?.trim() ?? '')
    }
    expect(titles).toContain('Alerts')
    expect(titles[titles.length - 1]).toBe('Your own learning')
    expect(titles.join()).not.toContain('Sentinel')
  })
}

test('the tour is skipped once seen in that mode', async ({ page }) => {
  await open(page, '&tourSeen=learner&path=/home', 1280, 860)
  await expect(page.getByTestId('quick-actions')).toBeVisible()
  await page.waitForTimeout(1500)
  await expect(page.getByTestId('tour-layer')).toHaveCount(0)
  await expect(page.getByTestId('tour-offer')).toHaveCount(0)
})

for (const [width, height] of [[360, 800], [1280, 860]] as const) {
  test(`first login shows only permitted modes and remembers Skip, at ${width}px`, async ({ page }) => {
    await open(page, '&path=/home', width, height)
    const offer = page.getByTestId('tour-chooser')
    await expect(offer).toContainText("who sees when you're online")
    const box = (await offer.boundingBox())!
    expect(box.x).toBeGreaterThanOrEqual(0)
    expect(box.x + box.width).toBeLessThanOrEqual(width)
    expect(box.y + box.height).toBeLessThanOrEqual(height)
    for (const button of await offer.getByRole('button').all()) expect((await button.boundingBox())!.height).toBeGreaterThanOrEqual(44)
    await page.waitForTimeout(1500)
    await expect(page.getByTestId('tour-layer')).toHaveCount(0)
    await expect(page.getByTestId('tour-start-guardian')).toHaveCount(0)
    await expect(page.getByTestId('tour-start-instructor')).toBeVisible()
    await page.getByTestId('tour-dismiss').click()
    await expect(offer).toHaveCount(0)
    await expect.poll(() => seenSetting(page)).toBe('["learner"]')
    await page.reload()
    await expect(page.getByRole('button', { name: /Account menu for/ })).toBeVisible()
    await page.waitForTimeout(1500)
    await expect(offer).toHaveCount(0)
    await expect(page.getByTestId('tour-layer')).toHaveCount(0)
  })
}

test('first Home opens one chooser and keeps the arrival actions after Skip', async ({ page }) => {
  await open(page, '&fresh=learner&arrival&path=/home', 1280, 860)
  const arrival = page.getByTestId('home-arrival')
  await expect(page.getByTestId('tour-chooser')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(arrival).toBeVisible()
  await expect(page.getByTestId('tour-offer')).toHaveCount(0)
  await expect(page.getByTestId('tour-layer')).toHaveCount(0)
  await arrival.getByRole('button', { name: 'Show me around' }).click()
  const card = page.getByTestId('tour-card')
  await expect(card).toContainText(/1 of \d/)
  await expect(arrival).toHaveCount(0)
  for (let i = 0; i < 10 && !(await card.getByTestId('presence-tour-panel').isVisible()); i++) await page.getByTestId('tour-next').click()
  await expect(card.getByTestId('presence-tour-panel')).toBeVisible()
})

for (const [width, height] of [[360, 800], [1280, 860]] as const) {
  test(`first login can switch from Guardian to Instructor at ${width}px`, async ({ page }) => {
    await open(page, '&mode=guardian&path=/guardian', width, height)
    const dialog = page.getByRole('dialog').filter({ has: page.getByTestId('tour-chooser') })
    await expect(dialog).toBeVisible()
    for (const id of ['learner', 'guardian', 'instructor']) {
      await expect(dialog.getByTestId('tour-start-' + id)).toBeVisible()
    }
    await dialog.getByTestId('tour-start-instructor').click()
    await expect(page.getByTestId('tour-card')).toContainText('Start something new')
    await expect(page.getByTestId('tour-offer')).toHaveCount(0)
    await page.getByTestId('tour-skip').click()
    await expect.poll(() => seenSetting(page)).toBe('["instructor"]')
  })
}
