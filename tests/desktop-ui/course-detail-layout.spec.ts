import { expect, test } from '@playwright/test'
import { openShell } from './appShellHelpers'

for (const width of [360, 1280, 2560]) {
  test(`course overview fits the content area at ${width}px`, async ({ page }) => {
    await openShell(page, '/courses/course-sorting', {
      viewport: { width, height: width > 1500 ? 1440 : 844 },
      theme: width === 1280 ? 'light' : 'dark',
      motion: 'off',
    })
    const overview = page.locator('.cd-page')
    const lessons = overview.locator('section').filter({ hasText: 'Bubble sort' })
    const details = overview.locator('aside')
    await expect(lessons).toBeVisible()
    await expect(details).toBeVisible()
    await expect(overview.getByRole('button', { name: /Continue Learning/i })).toBeVisible()
    const bounds = await overview.evaluate(el => {
      const box = el.getBoundingClientRect()
      const parent = el.parentElement!.getBoundingClientRect()
      return { width: box.width, offset: box.left + box.right - parent.left - parent.right, overflow: el.scrollWidth - el.clientWidth }
    })
    expect(bounds.overflow).toBeLessThanOrEqual(1)
    const list = (await lessons.boundingBox())!
    const aside = (await details.boundingBox())!
    if (width === 360) {
      expect(aside.y).toBeGreaterThanOrEqual(list.y + list.height - 1)
    } else {
      expect(Math.abs(bounds.offset)).toBeLessThanOrEqual(18)
      expect(bounds.width).toBeGreaterThan(width > 1500 ? 1400 : 900)
      expect(aside.x).toBeGreaterThan(list.x + list.width)
      expect(Math.abs(aside.y - list.y)).toBeLessThanOrEqual(1)
    }
  })
}

test('unenrolled learners see enrollment and course information together', async ({ page }) => {
  await openShell(page, '/courses/course-graphs', { viewport: { width: 1920, height: 1080 } })
  const overview = page.locator('.cd-page')
  await expect(overview.getByRole('button', { name: /enroll/i })).toBeInViewport()
  await expect(overview.locator('aside')).toBeInViewport()
  await expect(overview.getByRole('heading', { name: 'Course Content' })).toBeInViewport()
})
