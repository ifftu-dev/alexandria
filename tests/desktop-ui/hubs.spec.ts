import { expect, test } from '@playwright/test'
import { horizontalOverflow, navigateShell, openShell, PHONES, tabBar, THEMES } from './appShellHelpers'

const PHONE = PHONES[0]

for (const viewport of PHONES) {
  for (const theme of THEMES) {
    test(`hub sections fit ${viewport.width}px in ${theme}`, async ({ page }, info) => {
      await openShell(page, '/learn?tab=mine', { viewport, theme, call: false, covers: true, extra: '&resume&platform=ios' })
      for (const [hub, sections] of [['learn', ['mine', 'courses', 'tutorials', 'saved']], ['live', ['upcoming', 'classes', 'tutoring']]] as const) {
        for (const section of sections) {
          await navigateShell(page, `/${hub}?tab=${section}`)
          await expect(page.locator(`#${hub}-panel-${section}`)).toBeVisible()
          await expect(page.locator(`#${hub}-panel-${section} [aria-busy="true"]`)).toHaveCount(0)
          expect(await horizontalOverflow(page), `${hub} ${section}`).toEqual({ scrollers: [], outside: [] })
          await page.screenshot({ path: info.outputPath(`${hub}-${section}.png`) })
        }
      }
      await navigateShell(page, '/more')
      await expect(page.getByTestId('more-tools')).toBeVisible()
      expect(await horizontalOverflow(page), 'more').toEqual({ scrollers: [], outside: [] })
      await page.screenshot({ path: info.outputPath('more.png') })
    })
  }
}

test('a phone hub with no actions starts at its tabs', async ({ page }) => {
  await openShell(page, '/live?tab=upcoming', { viewport: PHONE, call: false })
  const bar = await page.locator('header').first().boundingBox()
  const tabs = await page.getByRole('tablist').first().boundingBox()
  expect(tabs!.y - (bar!.y + bar!.height)).toBeLessThan(32)
})

test('Courses resumes a course and splits courses from tutorials', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE, call: false, covers: true, extra: '&resume&platform=ios' })
  await tabBar(page).getByRole('button', { name: 'Courses', exact: true }).click()
  await expect(page.getByRole('tab')).toHaveText(['My learning', 'Courses', 'Tutorials', 'Saved'])
  await expect(page.getByRole('heading', { level: 1 })).toHaveText('Courses')
  await expect(page.getByTestId('learn-resume')).toBeVisible()
  await expect(page.getByTestId('learn-courses').getByRole('link').first()).toBeVisible()
  await expect(page.getByTestId('learn-tutorials')).toContainText('Recursion')
  await expect(page.getByTestId('learn-courses')).not.toContainText('Recursion')

  await page.getByRole('tab', { name: 'Tutorials' }).click()
  const panel = page.getByRole('tabpanel')
  await expect(panel).toContainText('Big-O')
  await expect(panel).not.toContainText('Sorting algorithms')
  await page.getByRole('tab', { name: 'Courses', exact: true }).click()
  await expect(panel).not.toContainText('Big-O')

  await page.getByRole('tab', { name: 'Saved' }).click()
  await expect(page.getByTestId('saved-notes')).toContainText('Insertion sort keeps the left side sorted.')
  await expect(page.getByTestId('saved-questions')).toContainText('Why is merge sort stable?')
  await page.getByRole('tab', { name: 'Courses', exact: true }).click()

  // Another tab and back returns to the section; tapping Courses again starts over.
  await tabBar(page).getByRole('button', { name: 'Live', exact: true }).click()
  await expect(page.getByRole('tab')).toHaveText(['Upcoming', 'Classes', 'Tutoring'])
  await tabBar(page).getByRole('button', { name: 'Courses', exact: true }).click()
  await expect(page.getByRole('tab', { name: 'Courses', exact: true })).toHaveAttribute('aria-selected', 'true')
  await tabBar(page).getByRole('button', { name: 'Courses', exact: true }).click()
  await expect(page.getByRole('tab', { name: 'My learning' })).toHaveAttribute('aria-selected', 'true')
})

test('the hub tab stays lit on what it holds', async ({ page }) => {
  await openShell(page, '/courses', { viewport: PHONE, call: false })
  await expect(page.getByTestId('mobile-tab-learn')).toHaveAttribute('aria-current', 'page')
  await navigateShell(page, '/tutoring')
  await expect(page.getByTestId('mobile-tab-live')).toHaveAttribute('aria-current', 'page')
  await navigateShell(page, '/goals')
  await expect(page.getByTestId('mobile-tab-live')).not.toHaveAttribute('aria-current', 'page')
})

test('joining from Live opens the class and tutoring dialogs', async ({ page }) => {
  await openShell(page, '/live?tab=upcoming', { viewport: PHONE, call: false })
  await page.getByTestId('live-join-class').click()
  await expect(page.getByRole('dialog')).toBeVisible()
  await openShell(page, '/live?tab=upcoming', { viewport: PHONE, call: false })
  await page.getByTestId('live-join-tutoring').click()
  await expect(page.getByRole('dialog')).toBeVisible()
})
