import { expect, test } from '@playwright/test'
import { box, openShell } from './appShellHelpers'

for (const width of [390, 900, 1280]) {
  test('chapter navigation toggles from the leading edge at ' + width, async ({ page }) => {
    await openShell(page, '/learn/course-sorting', { viewport: { width, height: 800 } })
    const toggle = page.getByRole('button', { name: /Open chapters/ })
    const side = page.locator('[data-player-sidebar]')
    if (width >= 1024) {
      const close = side.getByRole('button', { name: 'Close chapters' })
      const lesson = page.locator('[data-lesson-body]')
      const header = lesson.locator('[data-lesson-header]')
      const footer = page.locator('[data-player-footer]')
      await expect(close).toBeVisible()
      const panel = (await box(side))!
      expect((await box(header))!.left).toBeCloseTo(panel.right)
      expect((await box(footer))!.left).toBeCloseTo(panel.right)

      await close.press('Enter')
      await expect(side).toBeHidden()
      await expect(header.getByRole('button', { name: 'Open chapters' })).toBeFocused()
      expect((await box(header))!.left).toBeCloseTo(panel.left)
      expect((await box(footer))!.left).toBeCloseTo(panel.left)

      await toggle.press('Enter')
      await expect(close).toBeFocused()
      expect((await box(lesson))!.left).toBeCloseTo(panel.right)
      return
    }
    await toggle.click()
    const drawer = page.getByRole('dialog', { name: 'Chapters' })
    await expect(drawer).toBeVisible()
    await expect.poll(async () => Math.round((await drawer.boundingBox())!.x)).toBe(0)
    const rect = (await drawer.boundingBox())!
    expect(rect.width).toBeLessThan(width)
    expect(rect.height).toBe(800)
    await page.keyboard.press('Escape')
    await expect(drawer).toBeHidden()
    await expect(toggle).toBeFocused()
  })
}

test('app tabs are opt-in and reversible during a lesson', async ({ page }) => {
  await openShell(page, '/learn/course-sorting', { viewport: { width: 390, height: 844 } })
  const button = page.getByTestId('player-toggle-tabs')
  const tabs = page.getByRole('navigation', { name: 'Mobile bottom bar' })
  await expect(tabs).toBeHidden()
  await button.click()
  await expect(tabs).toBeVisible()
  await button.click()
  await expect(tabs).toBeHidden()
  await button.click()
  await tabs.getByRole('button', { name: 'Home' }).click()
  await expect(page).toHaveURL(/home/)
})
