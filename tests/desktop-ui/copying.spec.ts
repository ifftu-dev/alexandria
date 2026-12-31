import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, navigateShell, openShell, type ShellOptions } from './appShellHelpers'

// Copying reports: the author's form, the case page as each person sees it,
// and what a course page says once a council upheld one.

const PHONE = { width: 360, height: 800 }
const DESKTOP = { width: 1280, height: 860 }
const open = (page: Page, path: string, as: string, options: ShellOptions = {}) =>
  openShell(page, path, { viewport: DESKTOP, ...options, extra: `&reports=1&council=${as}` })

for (const theme of THEMES) for (const [size, viewport] of [['phone', PHONE], ['desktop', DESKTOP]] as const) {
  test(`every copying screen fits (${size}, ${theme})`, async ({ page }) => {
    const main = page.getByRole('main')
    const fits = async () => {
      await expect(main).not.toContainText(/did:|governance\./)
      expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
    }
    await open(page, '/courses/course-graphs/report', 'reporter', { theme, viewport })
    await expect(main.getByRole('button', { name: 'Send to Leo Fischer' })).toBeVisible()
    await fits()
    for (const [id, as, text] of [
      ['r-reply', 'author', 'Your reply'], ['r-answer', 'reporter', 'Leo Fischer has replied'], ['r-review', 'member', 'Your review'],
      ['r-appeal', 'member', 'Leo Fischer has appealed'], ['r-check', 'member', 'Leo Fischer published a new version'],
      ['r-ruled', 'author', 'Copied without credit'], ['r-split', 'signer', 'No ruling'],
    ] as const) {
      await open(page, `/community/reports/${id}`, as, { theme, viewport })
      await expect(main.getByText(text, { exact: true }).first()).toBeVisible()
      await fits()
    }
    await open(page, '/community', 'member', { theme, viewport })
    await expect(main.getByText('In review · 1 of 3 signed')).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true)
  })
}

test('the author of the copied course picks matches and sends the report', async ({ page }) => {
  await open(page, '/courses/course-graphs', 'reporter', { viewport: PHONE })
  const main = page.getByRole('main')
  await main.getByRole('link', { name: 'Report copying' }).click()
  const add = main.getByRole('button', { name: 'Add this match' })
  await expect(add).toBeDisabled()
  const sides = main.getByRole('radiogroup')
  const line = /Insertion sort works the way most people/
  await sides.nth(0).getByRole('radio', { name: line }).click()
  await sides.nth(1).getByRole('radio', { name: line }).click()
  await add.click()
  await expect(main.getByRole('heading', { name: '1 match', exact: true })).toBeVisible()
  await expect(main.getByText(/paragraph 1 matches yours in Insertion sort, paragraph 2/)).toBeVisible()
  await sides.nth(0).getByRole('radio', { name: line }).click()
  await sides.nth(1).getByRole('radio', { name: line }).click()
  await expect(add).toBeDisabled()
  const send = main.getByRole('button', { name: 'Send to Leo Fischer' })
  await expect(send).toBeDisabled()
  await main.getByLabel('What happened?').fill('One lesson is mine.')
  await send.click()
  await expect(main.getByText('Waiting for Leo Fischer')).toBeVisible()
  await expect(main.getByText('Private. Only you and Leo Fischer can see this.')).toBeVisible()
  await expect(main.getByText('One lesson is mine.')).toBeVisible()
  await main.getByRole('button', { name: 'Close the report' }).click()
  await expect(main.getByText('Sana Malik closed it. Nothing changes for the course.')).toBeVisible()
})

test('the author replies in private, then the reporter asks the council', async ({ page }) => {
  await open(page, '/courses/course-graphs', 'author')
  const main = page.getByRole('main')
  await main.getByRole('link', { name: 'Open the copying report' }).click()
  await expect(main.getByText('Private. Only you and Sana Malik can see this.')).toBeVisible()
  await expect(main.getByText('your reply becomes public')).toBeVisible()
  await main.getByRole('textbox', { name: 'Your reply' }).fill('Those were my class notes.')
  await main.getByRole('button', { name: 'Send reply' }).click()
  await expect(main.getByText('You have replied')).toBeVisible()
  await expect(main.getByText('Those were my class notes.')).toBeVisible()

  await open(page, '/community/reports/r-answer', 'reporter')
  await main.getByRole('button', { name: 'Ask the council to decide' }).click()
  await expect(main.getByText('The council is reviewing')).toBeVisible()
  await expect(main.getByText('Not yet')).toHaveCount(3)
})

test('a member signs a sealed review, and may step aside first', async ({ page }) => {
  await open(page, '/community', 'member')
  const main = page.getByRole('main')
  await expect(main.getByText('Your review is needed')).toBeVisible()
  await main.getByRole('link', { name: /Copying report.*In review/ }).click()
  await expect(main.getByText('Signed as Ravi Kumar. Please sign within 2 days.', { exact: false })).toBeVisible()
  await expect(main.getByRole('button', { name: 'Step aside' })).toBeVisible()
  await expect(main.getByText('Matching passages')).toBeVisible()
  await main.getByRole('button', { name: 'Show 1 more' }).click()
  const sign = main.getByRole('button', { name: 'Sign review' })
  await main.getByRole('radio', { name: /Copied without credit/ }).click()
  await expect(sign).toBeDisabled()
  await main.getByRole('textbox', { name: 'Your reason' }).fill('Three passages match in order.')
  await sign.click()
  await expect(main.getByText('You said “Copied without credit”')).toBeVisible()
  await expect(main.getByText('Nobody can read it yet.', { exact: false })).toBeVisible()
  await expect(main.getByText('Three passages match in order.')).toHaveCount(0)

  await open(page, '/community/reports/r-review', 'member')
  await main.getByRole('button', { name: 'Step aside' }).click()
  await expect(main.getByText('The council is reviewing')).toBeVisible()
  await expect(main.getByText('Priya Raghavan')).toBeVisible()
})

test('the author appeals once, and the other members decide', async ({ page }) => {
  await open(page, '/community/reports/r-ruled', 'author')
  const main = page.getByRole('main')
  await expect(main.getByRole('button', { name: 'Fix the course' })).toBeVisible()
  await main.getByRole('button', { name: 'Appeal' }).click()
  await main.getByRole('textbox', { name: 'Why is the ruling wrong?' }).fill('My notes are older.')
  await main.getByRole('button', { name: 'Send appeal' }).click()
  await expect(main.getByText('Leo Fischer has appealed')).toBeVisible()

  await open(page, '/community/reports/r-appeal', 'member')
  await expect(main.getByText('You and Mateo Álvarez did not review this report.', { exact: false })).toBeVisible()
  await main.getByRole('radio', { name: /Keep the ruling/ }).click()
  await main.getByRole('button', { name: 'Sign decision' }).click()
  await expect(main.getByText('The ruling stands after an appeal.')).toBeVisible()
})

test('a reviewer checks the new version before the course returns', async ({ page }) => {
  await open(page, '/community/reports/r-check', 'member')
  const main = page.getByRole('main')
  await expect(main.getByText('Adapted from “Algorithms, Step by Step”', { exact: false })).toBeVisible()
  await expect(main.getByText('No longer in the course: Merging two piles')).toBeVisible()
  await main.getByRole('radio', { name: /It is fixed/ }).click()
  await main.getByRole('button', { name: 'Sign decision' }).click()
  await expect(main.getByText('This ruling no longer keeps the course out of search.', { exact: false })).toBeVisible()
})

test('followers see why a course takes no new learners, and read the ruling', async ({ page }) => {
  await open(page, '/courses/course-graphs', 'member', { viewport: PHONE })
  const main = page.getByRole('main')
  await expect(main.getByRole('note')).toContainText('Parts of this course were copied without credit')
  await expect(main.getByRole('button', { name: 'Not taking new learners' })).toBeDisabled()
  await expect(main.getByRole('link', { name: 'Report copying' })).toHaveCount(0)
  await main.getByRole('link', { name: 'See the ruling' }).click()
  await expect(main.getByText('2 of 3 reviewers said “Copied without credit”', { exact: false })).toBeVisible()
  await expect(main.getByText('can see this', { exact: false })).toHaveCount(0)
  await navigateShell(page, '/community/reports/unknown')
  await expect(main.getByText('This report is not on this device')).toBeVisible()
})
