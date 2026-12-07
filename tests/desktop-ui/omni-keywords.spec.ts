import { expect, test } from '@playwright/test'

for (const [width, height, theme] of [[1280, 800, 'light'], [390, 844, 'dark'], [360, 800, 'light']] as const) {
  test(`keyword rank determines the first row and Enter target at ${width}px in ${theme} mode`, async ({ page }) => {
    await page.setViewportSize({ width, height })
    await page.goto(`/tests/desktop-ui/?screen=motion-surfaces&theme=${theme}`)
    await page.getByRole('button', { name: 'Open search' }).click()
    const dialog = page.getByRole('dialog', { name: /search/i })
    const input = dialog.getByRole('combobox')
    await input.fill('sort alg')
    const first = dialog.getByRole('option').first()
    await expect(first).toContainText('Sorting algorithms')
    await expect(first).toBeInViewport()
    await input.press('Enter')
    await expect(page.locator('output')).toHaveText('/courses/course-sorting')
  })
}
