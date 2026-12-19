import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, navigateShell, openShell } from './appShellHelpers'

// Discussions (topic chips, search, threaded comments, empty states) and the
// demo council (propose, discuss, vote, results), at phone and desktop width.

const PHONE = { width: 360, height: 800 }
const DESKTOP = { width: 1280, height: 860 }

/** The page never scrolls sideways; only the topic chip strip may, on purpose. */
async function noSideScroll(page: Page) {
  const strip = page.getByTestId('topic-chips')
  if (await strip.count()) {
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true)
    expect(await strip.evaluate(el => el.getBoundingClientRect().right <= document.documentElement.clientWidth + 1)).toBe(true)
    return
  }
  expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
}

for (const theme of THEMES) for (const [size, viewport] of [['phone', PHONE], ['desktop', DESKTOP]] as const) {
  test(`discussions filter by topic chip and search, with an empty state for each case (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/discussions', { theme, viewport, community: 'filled' })
    const main = page.getByRole('main')
    await expect(main.getByRole('button', { name: /All topics\s*7/ })).toBeVisible()
    await expect(main.locator('article').filter({ hasText: 'Animated data structures' })).toContainText('visualgo.net')
    await expect(main.locator('article').filter({ hasText: 'Which sort' })).toContainText('6 comments')
    if (size === 'phone') await expect(main.getByRole('heading', { name: 'Discussions', level: 1 })).toBeHidden()
    await noSideScroll(page)

    await main.getByRole('button', { name: /Languages\s*0/ }).click()
    await expect(main.getByText('Nothing in Languages yet')).toBeVisible()
    await expect(main.getByText(/No published threads/)).toHaveCount(0)
    await main.getByRole('button', { name: 'See all topics' }).click()

    await main.getByRole('searchbox', { name: 'Search discussions' }).fill('quantum')
    await expect(main.getByText('Nothing matches “quantum”')).toBeVisible()
    await main.getByRole('button', { name: 'Clear search' }).click()
    await expect(main.locator('article').filter({ hasText: 'Which sort' })).toBeVisible()
  })

  test(`a discussion with nothing in it says so once, with ways forward (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/discussions', { theme, viewport, community: 'empty' })
    await expect(page.getByRole('main').getByText('No discussions yet')).toBeVisible()
    await expect(page.getByRole('main').getByRole('button', { name: 'Check connection' })).toBeVisible()
    await noSideScroll(page)
  })

  test(`a post threads its comments and tags the author (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/discussions/t-sort', { theme, viewport, community: 'filled' })
    const main = page.getByRole('main')
    await expect(main.getByRole('heading', { name: '6 comments' })).toBeVisible()
    await expect(main.locator('article.comment').filter({ hasText: 'inversion count framing' }).first()).toContainText('Author')
    await expect(main.getByRole('textbox', { name: 'Comment' }).first()).toHaveAttribute('rows', '1')
    await noSideScroll(page)

    await navigateShell(page, '/discussions/t-bcrypt')
    await expect(main.getByText('No comments yet').first()).toBeVisible()
    await main.getByRole('button', { name: 'Write a comment' }).click()
    await expect(main.getByRole('textbox', { name: 'Comment' })).toBeFocused()
  })

  test(`the demo council lists proposals behind a demo banner (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/community', { theme, viewport })
    const main = page.getByRole('main')
    await expect(main.getByRole('note')).toContainText('Demo — will be cleared.')
    await expect(main.getByRole('tab', { name: /Open\s*2/ })).toBeVisible()
    await expect(main.getByText('Your vote is needed')).toBeVisible()
    await expect(main).not.toContainText(/did:/)
    await noSideScroll(page)
    await main.getByRole('tab', { name: /Rejected/ }).click()
    await expect(main.getByText('Lower the JavaScript fundamentals pass mark to 50%')).toBeVisible()
  })
}

test('a council member votes once, after confirming, and the tally updates', async ({ page }) => {
  await openShell(page, '/community/proposals/demo-p-ownership', { viewport: DESKTOP })
  const main = page.getByRole('main')
  await main.getByRole('radio', { name: 'For' }).click()
  await main.getByRole('button', { name: 'Cast vote' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog).toContainText('Cast a “For” vote?')
  await dialog.getByRole('button', { name: 'Cast vote' }).click()
  await expect(main.getByText('You voted For')).toBeVisible()
  await expect(main.getByText(/On track to pass/)).toBeVisible()
  await main.getByRole('button', { name: 'Demo: close voting now' }).click()
  await expect(main.getByText('Passed 3–1')).toBeVisible()
  await expect(main.getByText(/real skill map and pass marks are untouched/)).toBeVisible()
})

test('learners read and discuss but cannot vote or propose', async ({ page }) => {
  await openShell(page, '/community/council', { viewport: PHONE })
  const main = page.getByRole('main')
  await main.getByRole('button', { name: 'View as a learner' }).click()
  await expect(main.getByText('You are not on the council.')).toBeVisible()
  await expect(main.getByText('@ravi_k')).toBeVisible()
  await navigateShell(page, '/community/proposals/demo-p-ownership')
  await expect(main.getByRole('button', { name: 'Cast vote' })).toHaveCount(0)
  await expect(main.getByText(/Only council members vote/)).toBeVisible()
  await main.getByRole('textbox', { name: 'Comment' }).fill('A learner question')
  await main.getByRole('button', { name: 'Comment', exact: true }).click()
  await expect(main.getByText('A learner question')).toBeVisible()
  await navigateShell(page, '/community/proposals/new')
  await expect(main.getByText('Only council members propose')).toBeVisible()
})

test('a member proposes a pass-mark change through type, details and review', async ({ page }) => {
  await openShell(page, '/community/proposals/new', { viewport: PHONE })
  const main = page.getByRole('main')
  await main.getByRole('radio', { name: /Change a pass mark/ }).click()
  await main.getByRole('button', { name: 'Next' }).click()
  await expect(main.getByText('Now 70%')).toBeVisible()
  await expect(main.getByText(/Last 30 days on this device: 8 attempts/)).toBeVisible()
  await main.getByRole('textbox', { name: 'Why' }).fill('Recursion questions are skipped too often.')
  await main.getByRole('button', { name: 'Review' }).click()
  await expect(main.getByRole('heading', { name: 'Raise the Big-O & complexity pass mark to 80%' })).toBeVisible()
  await main.getByRole('button', { name: 'Publish proposal' }).click()
  await expect(main.getByRole('heading', { name: /Raise the Big-O & complexity pass mark to 80%/, level: 1 })).toBeVisible()
  await expect(main.getByText(/Voting opens in 2 days/)).toBeVisible()
  await noSideScroll(page)
})

test('clearing the demo leaves the council and an empty list', async ({ page }) => {
  await openShell(page, '/community/council', { viewport: DESKTOP })
  const main = page.getByRole('main')
  await main.getByRole('button', { name: 'Clear proposals' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Clear proposals' }).click()
  await navigateShell(page, '/community')
  await expect(main.getByText('No proposals yet')).toBeVisible()
  await expect(main.getByRole('button', { name: 'Start a proposal' })).toBeVisible()
})
