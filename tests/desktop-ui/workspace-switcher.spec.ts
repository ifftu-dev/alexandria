import { expect, test, type Page } from '@playwright/test'
import { THEMES, appTopBar, box, navigateShell, openShell } from './appShellHelpers'

// The top bar switches the private workspace on every page. The fixture has
// "Exam prep" (one course, goal and class) and an empty one with a long name.

const trigger = (page: Page) => appTopBar(page).getByTestId('workspace-trigger')
const option = (page: Page, id: string) => page.getByTestId(`workspace-option-${id}`)
const context = (page: Page) => page.getByTestId('workspace-filtered-count')
const path = (page: Page) =>
  page.evaluate(() => (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path())
const SIZES = [
  ['desktop', { width: 1280, height: 800 }, 'macos'], ['narrow desktop', { width: 800, height: 700 }, 'macos'],
  ['phone', { width: 360, height: 780 }, 'ios'], ['narrow phone', { width: 310, height: 700 }, 'android'],
] as const

const open = (page: Page, viewport: { width: number, height: number }, platform: string, extra = '', options: Parameters<typeof openShell>[2] = {}) =>
  openShell(page, '/home', { viewport, started: true, covers: true, motion: 'off', ...options, extra: `&resume&platform=${platform}${extra}` })

async function expectRow(page: Page, width: number) {
  const boxes = await Promise.all((await appTopBar(page).getByRole('button').filter({ visible: true }).all()).map(async item => (await box(item))!))
  boxes.sort((a, b) => a.left - b.left)
  expect(boxes[0]!.left).toBeGreaterThanOrEqual(0)
  expect(boxes[boxes.length - 1]!.right).toBeLessThanOrEqual(width)
  for (let i = 1; i < boxes.length; i++) expect(boxes[i]!.left).toBeGreaterThanOrEqual(boxes[i - 1]!.right - 0.5)
}

for (const theme of THEMES) for (const [size, viewport, platform] of SIZES) {
  test(`switches across pages from the bar (${size}, ${theme})`, async ({ page }, info) => {
    const shot = (name: string) => page.screenshot({ path: info.outputPath(`${name}-${size.replace(' ', '-')}-${theme}.png`) })
    await open(page, viewport, platform, '&workspaces', { theme })
    await expect(trigger(page)).toHaveAccessibleName('Workspace: All Learning')
    await expect(context(page)).toHaveCount(0)
    await expectRow(page, viewport.width)
    if (size.includes('phone')) {
      const target = (await box(trigger(page)))!
      expect(Math.min(target.width, target.height)).toBeGreaterThanOrEqual(44)
    }
    await expect(page.getByTestId('workspace-name')).toBeVisible({ visible: size !== 'narrow desktop' })

    await trigger(page).click()
    await expect(option(page, 'all')).toBeFocused()
    await shot('picker')
    for (const id of ['all', 'ws-exam', 'ws-empty']) {
      const row = (await box(option(page, id)))!
      expect(row.height).toBeGreaterThanOrEqual(44)
      expect(row.left).toBeGreaterThanOrEqual(0)
      expect(row.right).toBeLessThanOrEqual(viewport.width)
    }
    await option(page, 'ws-exam').click()
    await expect(option(page, 'ws-exam')).toHaveCount(0)
    await expect(trigger(page)).toBeFocused()
    await expect(trigger(page)).toHaveAccessibleName('Workspace: Exam prep')
    await expect(context(page)).toContainText('Exam prep')
    await expect(page.getByTestId('home-goal-goal-recursion')).toHaveCount(0)
    await shot('home-filtered')

    for (const route of ['/courses', '/goals', '/classrooms']) {
      await navigateShell(page, route)
      await expect(context(page)).toHaveCount(1)
      await expect(context(page)).toContainText('Exam prep')
    }
    // Pages the workspace does not filter still say which one is active.
    await navigateShell(page, '/skills')
    await expect(trigger(page)).toHaveAccessibleName('Workspace: Exam prep')
    await expect(context(page)).toHaveCount(0)

    await navigateShell(page, '/courses')
    await trigger(page).click()
    await option(page, 'ws-empty').click()
    await expect(page.getByTestId('courses-workspace-empty')).toBeVisible()
    await expectRow(page, viewport.width)
    await shot('courses-empty')
    await page.getByTestId('courses-workspace-show-all').click()
    await expect(trigger(page)).toHaveAccessibleName('Workspace: All Learning')
  })
}

for (const [size, viewport, platform] of [SIZES[0], SIZES[2]]) {
  test(`before any workspace exists, All Learning and management are there (${size})`, async ({ page }, info) => {
    await open(page, viewport, platform)
    await trigger(page).click()
    await expect(option(page, 'all')).toBeVisible()
    await page.screenshot({ path: info.outputPath(`picker-first-${size}.png`) })
    await page.getByTestId('workspace-manage').click()
    await expect.poll(() => path(page)).toBe('/settings/personalization?group=workspaces')
    await expect(page.getByTestId('workspace-manage')).toHaveCount(0)
  })

  test(`a failed switch says so, keeps the workspace, and can be retried (${size})`, async ({ page }) => {
    await open(page, viewport, platform, '&workspaces&workspaceFailures=1')
    await trigger(page).click()
    await option(page, 'ws-exam').click()
    await expect(page.getByTestId('workspace-error')).toBeVisible()
    await expect(trigger(page)).toHaveAccessibleName('Workspace: All Learning')
    await option(page, 'ws-exam').click()
    await expect(trigger(page)).toHaveAccessibleName('Workspace: Exam prep')
  })

  test(`Urdu mirrors the switcher (${size})`, async ({ page }, info) => {
    await open(page, viewport, platform, '&workspaces', { locale: 'ur' })
    await expectRow(page, viewport.width)
    await trigger(page).click()
    const row = (await box(option(page, 'ws-exam')))!
    expect(row.left).toBeGreaterThanOrEqual(0)
    expect(row.right).toBeLessThanOrEqual(viewport.width)
    await page.screenshot({ path: info.outputPath(`picker-urdu-${size}.png`) })
  })
}

test('the keyboard drives the menu without turning lessons behind it', async ({ page }) => {
  await open(page, SIZES[0][1], 'macos', '&workspaces')
  await page.getByTestId('home-resume').getByRole('link').click()
  await expect.poll(() => path(page)).toMatch(/^\/learn\//)
  await expect(page.locator('[data-player-sidebar]')).toBeVisible()
  const lesson = await path(page)
  await trigger(page).focus()
  await page.keyboard.press('Enter')
  await expect(option(page, 'all')).toBeFocused()
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('ArrowDown')
  await expect(option(page, 'ws-exam')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(trigger(page)).toBeFocused()
  expect(await path(page)).toBe(lesson)
  await page.keyboard.press('Enter')
  await page.keyboard.press('ArrowDown')
  await page.keyboard.press('Enter')
  await expect(trigger(page)).toHaveAccessibleName('Workspace: Exam prep')
  await page.goBack()
  await expect(context(page)).toContainText('Exam prep')
})

test('the phone player stays free of the bar, and Home keeps the workspace on return', async ({ page }) => {
  await open(page, SIZES[2][1], 'ios', '&workspaces')
  await trigger(page).click()
  await option(page, 'ws-exam').click()
  await page.getByTestId('home-resume').getByRole('link').click()
  await expect.poll(() => path(page)).toMatch(/^\/learn\/course-sorting/)
  await expect(trigger(page)).toHaveCount(0)
  await page.goBack()
  await expect(trigger(page)).toHaveAccessibleName('Workspace: Exam prep')
  await expect(context(page)).toContainText('Exam prep')
})
