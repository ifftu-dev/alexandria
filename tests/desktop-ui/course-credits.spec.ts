import { expect, test, type Page } from '@playwright/test'
import { openShell } from './appShellHelpers'

// A course says what others may do with it and what it builds on: in the
// editor, on the course page, under each lesson, and in a reused lesson.

const noOverflow = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)

test('an author credits a lesson and picks a licence that fits', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=course-editor')
  await page.locator('[data-outline-element]').first().click()
  const credits = page.locator('[data-lesson-credits-editor]')
  await credits.getByRole('button', { name: 'Add credit' }).click()
  const dialog = page.getByRole('dialog', { name: 'Add credit' })
  await dialog.getByRole('button', { name: 'Add credit' }).click()
  await expect(dialog).toContainText('Give it a title.')
  await dialog.getByLabel('Title').fill('Safety at work')
  await dialog.getByLabel('Authors').fill('Sana Malik')
  await dialog.getByLabel('Year').fill('2024')
  await dialog.getByLabel('Link').fill('javascript:alert(1)')
  await expect(dialog).toContainText('Use a full web address')
  await dialog.getByLabel('Link').fill('https://example.org/safety')
  await dialog.getByLabel('Its licence').selectOption('cc-by-sa')
  await dialog.getByRole('button', { name: 'Add credit' }).click()
  await expect(dialog).toBeHidden()
  await expect(credits).toContainText('Web page by Sana Malik, 2024 · CC BY-SA')
  await credits.getByLabel('How Safety at work is used').selectOption('adapted')

  await page.getByRole('button', { name: /Review and publish|Review & publish/i }).first().click()
  const licence = page.locator('[data-licence-picker]')
  await expect(licence.getByRole('radio', { name: /^CC BY Suggested/ })).toBeChecked()
  await expect(licence.locator('[data-licence-mismatches]')).toContainText('publish under CC BY-SA')
  await licence.getByRole('radio', { name: /^CC BY-SA/ }).click()
  await expect(licence.getByRole('radio', { name: /^CC BY-SA/ })).toBeChecked()
  await expect(licence.locator('[data-licence-mismatches]')).toHaveCount(0)
})

for (const [width, theme] of [[1280, 'light'], [360, 'dark']] as const) {
  test(`a teacher reuses a lesson from the course page at ${width}px`, async ({ page }) => {
    await openShell(page, '/courses/course-open', { viewport: { width, height: 844 }, theme, instructor: true, motion: 'off' })
    const card = page.locator('[data-course-credits]')
    await expect(card).toContainText('Share and change it with credit.')
    await expect(card).toContainText('Paper by E. F. Moore, 1959 · Quoted in lessons 1, 2')
    await expect(card.getByRole('link', { name: 'The shortest path through a maze' })).toHaveAttribute('href', 'https://example.org/maze')
    await card.getByRole('button', { name: 'Reuse a lesson' }).click()
    const dialog = page.getByRole('dialog', { name: 'Reuse a lesson' })
    await expect(dialog.getByRole('checkbox', { name: /The city map/ })).toBeDisabled()
    const copy = dialog.getByRole('button', { name: /^Copy/ })
    await expect(copy).toBeDisabled()
    await dialog.getByRole('checkbox', { name: /Breadth-first search/ }).check()
    await expect(dialog).toContainText('Breadth-first search, from Graph search for everyone by Leo Fischer · CC BY. Adapted.')
    expect(await noOverflow(page)).toBe(true)
    await copy.click()
    await expect.poll(() => page.evaluate(() => (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path())).toMatch(/^\/instructor\/composer\//)
  })
}

test('a learner sees the credits but no reuse button, and nothing stated on an older course', async ({ page }) => {
  await openShell(page, '/courses/course-open', { motion: 'off' })
  await expect(page.locator('[data-course-credits]')).toContainText('CC BY')
  await expect(page.getByRole('button', { name: 'Reuse a lesson' })).toHaveCount(0)
  await openShell(page, '/courses/course-sorting', { motion: 'off' })
  await expect(page.locator('[data-course-credits]')).toContainText('No licence stated')
})

for (const [width, theme] of [[1280, 'light'], [360, 'dark']] as const) {
  test(`a learner sees what AI did before reading a lesson at ${width}px`, async ({ page }, info) => {
    await openShell(page, '/learn/course-open?element=open-1', { viewport: { width, height: 844 }, theme, motion: 'off' })
    const credit = page.getByTestId('lesson-made-with')
    await credit.getByText('Made with AI help').click()
    await expect(credit).toContainText('Lesson text: made by AI, edited by the instructor. Model: open-model-8b')
    await expect(credit).toContainText('Quiz: made by AI. Model: open-model-8b')
    await expect(credit).toContainText('The instructor chose what to keep.')
    expect(await noOverflow(page)).toBe(true)
    await page.screenshot({ path: info.outputPath('made-with.png') })
    await openShell(page, '/learn/course-open?element=open-2', { viewport: { width, height: 844 }, theme, motion: 'off' })
    await expect(page.getByTestId('lesson-made-with')).toHaveCount(0)
  })
}
