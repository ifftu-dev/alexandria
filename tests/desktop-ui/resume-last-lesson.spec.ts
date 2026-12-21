import { expect, test, type Page } from '@playwright/test'
import { navigateShell, openShell, PHONES } from './appShellHelpers'

// The course reopens at the lesson the learner last opened, from the player
// itself and from Home's continue card and resume hero. The fixture backend
// stores the last lesson on the enrolment and answers the resume order the
// Rust side owns; its rules have their own command tests.

/** The open lesson's text, which every viewport shows (the phone header has no lesson heading). */
const lesson = (page: Page, name: string) => page.getByText(`${name} compares neighbouring items`)

for (const viewport of [PHONES[0], { width: 1440, height: 900 }]) {
  test(`reopening the course opens the last lesson at ${viewport.width}px`, async ({ page }) => {
    await openShell(page, '/learn/course-sorting?element=reading-3', { viewport })
    await expect(lesson(page, 'Merge sort')).toBeVisible()

    await navigateShell(page, '/home')
    await navigateShell(page, '/learn/course-sorting')
    await expect(lesson(page, 'Merge sort')).toBeVisible()
    await expect(page).toHaveURL(/#\/learn\/course-sorting\?element=reading-3$/)

    // Moving on records the new lesson too.
    await page.keyboard.press('ArrowLeft')
    await expect(lesson(page, 'Insertion sort')).toBeVisible()
    await navigateShell(page, '/home')
    await navigateShell(page, '/learn/course-sorting')
    await expect(lesson(page, 'Insertion sort')).toBeVisible()
  })
}

test('Home\'s continue card and resume hero open the last lesson', async ({ page }) => {
  await openShell(page, '/learn/course-sorting?element=reading-3', { viewport: PHONES[0], theme: 'dark' })
  await expect(lesson(page, 'Merge sort')).toBeVisible()

  await navigateShell(page, '/home')
  await page.getByRole('link', { name: /Sorting algorithms/ }).click()
  await expect(lesson(page, 'Merge sort')).toBeVisible()
  await expect(page).toHaveURL(/#\/learn\/course-sorting\?element=reading-3$/)

  await navigateShell(page, '/home')
  await page.getByRole('link', { name: 'Resume course', exact: true }).click()
  await expect(lesson(page, 'Merge sort')).toBeVisible()
  await expect(page).toHaveURL(/#\/learn\/course-sorting\?element=reading-3$/)
})
