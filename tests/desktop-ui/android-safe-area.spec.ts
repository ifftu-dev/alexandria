import { expect, test, type Page } from '@playwright/test'
import { appTopBar, box, openShell, phoneDock, tabBar } from './appShellHelpers'

test('a landscape phone clears the cutout and the system navigation buttons', async ({ page }) => {
  await openShell(page, '/home', { viewport: { width: 915, height: 412 } })
  await page.evaluate(() => {
    const root = document.documentElement.style
    root.setProperty('--sal', '52px')
    root.setProperty('--sar', '48px')
  })

  const bar = await box(appTopBar(page))
  expect(bar?.left).toBe(52)
  expect(bar?.right).toBe(867)
})

test('the landscape player keeps its footer above the gesture bar', async ({ page }) => {
  await openShell(page, '/learn/course-sorting', { viewport: { width: 915, height: 412 } })
  const next = page.getByRole('button', { name: 'Next' })
  await expect(next).toBeVisible()
  const before = await next.boundingBox()
  if (!before) throw new Error('Next has no rendered bounds')
  await page.evaluate(() => document.documentElement.style.setProperty('--sab', '24px'))
  await expect.poll(async () => (await next.boundingBox())?.y).toBe(before.y - 24)
})

// Insets the native shell published on an API 28 emulator with a tall cutout
// and three-button navigation (412 x 846 CSS px). Its stock WebView cannot run
// the app, so its layout is checked here with the values it measured.
const API28_PORTRAIT = { width: 412, height: 846 }
const API28_LANDSCAPE = { width: 846, height: 412 }

async function setInsets(page: Page, insets: Record<'--sat' | '--sar' | '--sab' | '--sal', string>) {
  await page.evaluate(values => {
    for (const [name, value] of Object.entries(values)) document.documentElement.style.setProperty(name, value)
  }, insets)
}

test('an API 28 portrait phone keeps the top bar below the cutout and the tabs above the buttons', async ({ page }) => {
  await openShell(page, '/home', { viewport: API28_PORTRAIT })
  await setInsets(page, { '--sat': '48px', '--sar': '0px', '--sab': '48px', '--sal': '0px' })

  await expect.poll(async () => (await box(appTopBar(page)))?.top).toBe(48)
  expect((await box(phoneDock(page)))?.bottom).toBe(API28_PORTRAIT.height)
  const safeBottom = API28_PORTRAIT.height - 48
  expect((await box(tabBar(page)))?.bottom).toBe(safeBottom)
  for (const tab of await tabBar(page).getByRole('button').all()) {
    expect((await box(tab))!.bottom).toBeLessThanOrEqual(safeBottom)
  }
})

test('the API 28 portrait player keeps its footer above the navigation buttons', async ({ page }) => {
  await openShell(page, '/learn/course-sorting', { viewport: API28_PORTRAIT })
  await setInsets(page, { '--sat': '48px', '--sar': '0px', '--sab': '48px', '--sal': '0px' })

  const next = page.getByRole('button', { name: 'Next' })
  await expect(next).toBeVisible()
  await expect.poll(async () => (await box(next))?.bottom).toBeLessThanOrEqual(846 - 48)
})

test('an API 28 landscape phone keeps the top bar between the buttons and the cutout', async ({ page }) => {
  await openShell(page, '/home', { viewport: API28_LANDSCAPE })
  await setInsets(page, { '--sat': '0px', '--sar': '48px', '--sab': '0px', '--sal': '48px' })

  await expect.poll(async () => (await box(appTopBar(page)))?.left).toBe(48)
  expect((await box(appTopBar(page)))?.right).toBe(846 - 48)
})
