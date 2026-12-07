import { expect, test } from '@playwright/test'
import { navigateShell, openShell, PHONES } from './appShellHelpers'

test('a citation into another course replaces the open lesson', async ({ page }) => {
  await openShell(page, '/learn/course-sorting?element=reading-1')
  await expect(page.getByRole('heading', { name: 'Bubble sort', exact: true })).toBeVisible()
  await navigateShell(page, '/learn/tutorial-recursion?element=video-recursion')
  await expect(page.getByRole('heading', { name: 'The base case', exact: true })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Bubble sort', exact: true })).toHaveCount(0)
})

test('Next twice keeps one player history entry and names the third lesson', async ({ page }) => {
  await openShell(page, '/courses/course-sorting', { viewport: PHONES[0] })
  await page.getByRole('button', { name: 'Continue Learning', exact: true }).click()
  const next = page.getByRole('button', { name: 'Next', exact: true })
  await next.click()
  await next.click()
  await expect(page.getByRole('button', { name: /Open chapters.*Merge sort/ })).toBeVisible()
  await expect(page).toHaveURL(/#\/learn\/course-sorting\?element=reading-3$/)
  await page.goBack()
  await expect(page).toHaveURL(/#\/courses\/course-sorting$/)
  await expect(page.getByRole('heading', { name: 'Sorting algorithms' }).first()).toBeVisible()
})

test('a lesson link opens at its lesson and arrow keys update the address', async ({ page }) => {
  await openShell(page, '/learn/course-sorting?from=chat&element=reading-2', { theme: 'dark' })
  const heading = (name: string) => page.getByRole('heading', { name, exact: true })
  await expect(heading('Insertion sort')).toBeVisible()
  await page.keyboard.press('ArrowLeft')
  await expect(heading('Bubble sort')).toBeVisible()
  await expect(page).toHaveURL(/#\/learn\/course-sorting\?from=chat&element=reading-1$/)
  await page.keyboard.press('ArrowRight')
  await expect(heading('Insertion sort')).toBeVisible()
  await expect(page).toHaveURL(/#\/learn\/course-sorting\?from=chat&element=reading-2$/)
})
