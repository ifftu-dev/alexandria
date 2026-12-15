import { expect, test } from '@playwright/test'

for (const [width, height] of [[1280, 800], [390, 844], [360, 800]] as const) {
  for (const theme of ['light', 'dark']) {
    test(`the automatic title setting toggles at ${width}px in ${theme} mode`, async ({ page }) => {
      await page.setViewportSize({ width, height })
      await page.goto('/tests/desktop-ui/?screen=motion-surfaces&path=/chat-host')
      // The chat header's More opens a menu; the phone tab bar has a More tab too.
      const menu = page.getByRole('button', { name: 'More', exact: true }).and(page.locator('[aria-haspopup="menu"]'))
      await menu.waitFor()
      await page.locator('html').evaluate((el, dark) => el.classList.toggle('dark', dark), theme === 'dark')
      await menu.click()
      const toggle = page.getByRole('menuitemcheckbox', { name: 'Name chats automatically' })
      await expect(toggle).toBeInViewport({ ratio: 1 })
      await expect(toggle).toBeChecked()
      await toggle.click()
      await expect(toggle).not.toBeChecked()
    })
  }
}
