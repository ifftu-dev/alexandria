import { expect, test } from '@playwright/test'
import { navigateShell, openShell, PHONES, THEMES } from './appShellHelpers'

const desktop = { width: 1280, height: 800 }
for (const viewport of [...PHONES, desktop]) {
  for (const theme of THEMES) {
    test(`text reopens at its reading position until completed at ${viewport.width} in ${theme}`, async ({ page }) => {
      const route = '/learn/course-sorting?element=reading-2'
      await openShell(page, route, { viewport, theme })
      const body = page.locator('[data-lesson-body]')
      const scroller = viewport === desktop ? body.locator('.lesson-content') : body
      const text = body.getByText(/Insertion sort, step 1:/)
      await expect(text).toBeVisible()
      const halfway = await scroller.evaluate(el => {
        el.scrollTop = Math.round((el.scrollHeight - el.clientHeight) / 2)
        return el.scrollTop
      })
      expect(halfway).toBeGreaterThan(0)
      await navigateShell(page, '/courses/course-sorting')
      await navigateShell(page, route)
      await expect(text).toBeVisible()
      await expect.poll(() => scroller.evaluate(el => el.scrollTop)).toBe(halfway)

      await page.getByRole('button', { name: 'Mark complete' }).click()
      await expect(body.getByText(/Merge sort, step 1:/)).toBeVisible()
      await navigateShell(page, '/courses/course-sorting')
      await navigateShell(page, route)
      await expect(text).toBeVisible()
      await expect.poll(() => scroller.evaluate(el => el.scrollTop)).toBe(0)
    })
  }
}
