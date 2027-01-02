import { expect, test } from '@playwright/test'
import { THEMES, horizontalOverflow, openShell } from './appShellHelpers'

// What a course page says when most of its text is also in another course.

for (const theme of THEMES) for (const [size, viewport] of [['phone', { width: 360, height: 800 }], ['desktop', { width: 1280, height: 860 }]] as const) {
  test(`a reader compares the passages (${size}, ${theme})`, async ({ page }, info) => {
    await openShell(page, '/courses/course-graphs', { theme, viewport, motion: 'off', extra: '&overlap=1' })
    const note = page.locator('[data-course-match-note]')
    await expect(note).toContainText('Most of this text is also in another course')
    await expect(note).toContainText("We don't know who wrote it first.")
    await expect(note).toContainText('Graphs for beginners on Nov 12, 2026, this course on Dec 28, 2026')
    await expect(note.getByRole('link', { name: 'Graphs for beginners' })).toHaveAttribute('href', /\/courses\/course-beginners$/)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
    await note.screenshot({ path: info.outputPath(`note-${size}-${theme}.png`) })
    await note.getByRole('button', { name: 'Compare the passages' }).click()
    const passages = page.getByRole('dialog')
    await expect(passages.locator('mark')).toHaveCount(2)
    await expect(passages).toContainText('A match is not proof of copying.')
    await expect(page.locator('[data-backdrop]')).toHaveCSS('opacity', '1')
    await page.screenshot({ path: info.outputPath(`passages-${size}-${theme}.png`) })
  })
}

test('a notification opens the passages at once, and a failure is said plainly', async ({ page }) => {
  await openShell(page, '/courses/course-graphs?compare=course-sorting', { extra: '&overlap=1' })
  await expect(page.getByRole('dialog').locator('mark')).toHaveCount(2)
  await openShell(page, '/courses/course-graphs?compare=course-sorting', { extra: '&overlap=failed' })
  await expect(page.getByRole('dialog').getByRole('alert')).toContainText('Try again when you are online.')
  await expect(page.getByRole('dialog')).not.toContainText('matches_unavailable')
})

test('a course with no such match says nothing', async ({ page }) => {
  await openShell(page, '/courses/course-graphs')
  await expect(page.getByRole('main').getByRole('heading', { name: 'Graph search' }).first()).toBeVisible()
  await expect(page.locator('[data-course-match-note]')).toHaveCount(0)
})
