import { expect, test, type Page } from '@playwright/test'
import { box, openShell } from './appShellHelpers'

const phone = { width: 360, height: 780 }
const desktop = { width: 1280, height: 800 }

async function openGear(page: Page) {
  await page.getByTestId('home-customize-btn').click()
  const dialog = page.getByRole('dialog', { name: 'Customize Home' })
  await expect(dialog).toBeVisible()
  return dialog
}

const row = (page: Page, id: string) => page.getByTestId(`home-section-row-${id}`)
const section = (page: Page, id: string) => page.getByTestId(`home-widget-${id}`)

for (const [platform, viewport] of [['ios', phone], ['macos', desktop]] as const) {
  test(`resume and metrics share one row on ${platform}`, async ({ page }) => {
    await openShell(page, '/home', { extra: `&platform=${platform}`, viewport, started: true, motion: 'off' })
    await expect(page.getByTestId('home-resume')).toBeVisible()
    const hero = (await box(section(page, 'hero')))!
    const metrics = (await box(section(page, 'skill_progress')))!
    expect(Math.abs(hero.top - metrics.top)).toBeLessThanOrEqual(1)
    expect(hero.right).toBeLessThan(metrics.left)
    expect(metrics.right).toBeLessThanOrEqual(viewport.width)
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(viewport.width)
  })
}

test('highlights stack at a tiny width or with enlarged text', async ({ page }) => {
  await openShell(page, '/home', { extra: '&platform=ios', viewport: { ...phone, width: 310 }, started: true, motion: 'off' })
  await expect(page.getByTestId('home-resume')).toBeVisible()
  const stacked = async () => {
    expect((await box(section(page, 'skill_progress')))!.top).toBeGreaterThanOrEqual((await box(section(page, 'hero')))!.bottom)
  }
  await stacked()
  await page.setViewportSize(phone)
  await page.locator('html').evaluate(el => el.style.fontSize = '22px')
  await stacked()
})

test('Home gear exposes the applicable navigation, widgets, workspaces, and links to Settings', async ({ page }) => {
  await openShell(page, '/home', { extra: '&platform=ios', viewport: phone, motion: 'off' })
  const dialog = await openGear(page)
  await dialog.getByRole('tab', { name: 'Navigation' }).click()
  await expect(dialog.getByTestId('mobile-active-list')).toBeVisible()
  await expect(dialog.getByTestId('nav-landing-select')).toBeVisible()
  await expect(dialog.getByTestId('topbar-pin-home')).toBeHidden()
  await dialog.getByRole('tab', { name: 'Widgets' }).click()
  await expect(dialog.getByTestId('widget-card-continue_learning')).toBeVisible()
  await dialog.getByRole('tab', { name: 'Private workspaces' }).click()
  await expect(dialog.getByRole('heading', { name: 'Private workspaces' })).toBeVisible()
  await dialog.getByRole('tab', { name: 'More', exact: true }).click()
  await expect(dialog.getByRole('link', { name: 'Appearance' })).toBeVisible()
  await expect(dialog.getByRole('link', { name: 'Language' })).toBeVisible()
  await dialog.getByRole('link', { name: 'Reading & focus preferences' }).click()
  await expect(dialog).toBeHidden()
  await expect.poll(() => page.evaluate(() =>
    (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path(),
  )).toBe('/settings/personalization?group=learning')

  await openShell(page, '/home', { extra: '&platform=macos', viewport: desktop, motion: 'off' })
  await openGear(page)
  await dialog.getByRole('tab', { name: 'Navigation' }).click()
  await expect(dialog.getByText('Desktop sidebar & top bar', { exact: true })).toBeVisible()
})

test('desktop drag and keyboard moves persist per native family and reset to the default', async ({ page }) => {
  const fixture = { viewport: desktop, extra: '&platform=macos', persistSettings: true, motion: 'off' } as const
  await openShell(page, '/home', fixture)
  let dialog = await openGear(page)
  const handle = dialog.getByTestId('home-section-drag-tutorials')
  const from = (await box(handle))!
  const to = (await box(row(page, 'goals')))!
  await page.mouse.move(from.left + from.width / 2, from.top + from.height / 2)
  await page.mouse.down()
  await page.mouse.move(from.left + from.width / 2, to.top + 4, { steps: 6 })
  await page.mouse.up()
  await expect(row(page, 'goals').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'tutorials')
  await dialog.getByTestId('home-section-down-goals').press('Enter')
  await expect(row(page, 'goals').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
  await dialog.getByRole('button', { name: 'Close' }).click()
  await expect.poll(async () => (await box(section(page, 'tutorials')))!.top).toBeLessThan((await box(section(page, 'courses')))!.top)

  await openShell(page, '/home', { ...fixture, viewport: phone, extra: '&platform=ios' })
  dialog = await openGear(page)
  await expect(row(page, 'tutorials').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
  await openShell(page, '/home', { ...fixture, viewport: phone })
  dialog = await openGear(page)
  await expect(row(page, 'goals').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
  await dialog.getByTestId('home-section-reset').click()
  await expect(row(page, 'tutorials').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
})

test.describe('phone touch', () => {
  test.use({ hasTouch: true })

  test('a touch drag reorders individual Home sections and keeps hidden widgets in the list', async ({ page, browserName }) => {
    test.skip(browserName !== 'chromium', 'Touch drag is driven by Chromium DevTools touch events.')
    await openShell(page, '/home', { viewport: phone, extra: '&platform=ios', started: true, motion: 'off' })
    const dialog = await openGear(page)
    const handle = dialog.getByTestId('home-section-drag-goals')
    const from = (await box(handle))!
    const to = (await box(row(page, 'metrics')))!
    const x = Math.round(from.left + from.width / 2)
    const client = await page.context().newCDPSession(page)
    await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y: Math.round(from.top + from.height / 2) }] })
    await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x, y: Math.round(to.top + 4) }] })
    await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] })
    await expect(row(page, 'metrics').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'goals')

    await dialog.getByRole('tab', { name: 'Widgets' }).click()
    await dialog.getByTestId('widget-toggle-upcoming_deadlines').click()
    await dialog.getByTestId('widget-save').click()
    await expect(dialog.getByTestId('widget-status')).toBeVisible()
    await dialog.getByRole('tab', { name: 'Home sections' }).click()
    await expect(row(page, 'goals')).toContainText('Hidden')
    await expect(row(page, 'metrics').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'goals')
    await dialog.getByRole('button', { name: 'Close' }).click()
    await expect(section(page, 'upcoming_deadlines')).toHaveCount(0)
  })
})
