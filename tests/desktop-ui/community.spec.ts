import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, navigateShell, openShell } from './appShellHelpers'

// Discussions (topic chips, search, threaded comments, empty states) and test
// councils (set-up, following, proposing, voting, results), at phone and
// desktop width.

const PHONE = { width: 360, height: 800 }
const DESKTOP = { width: 1280, height: 860 }

/** The page never scrolls sideways; only a chip strip may, on purpose. */
async function noSideScroll(page: Page) {
  const strip = page.getByTestId('topic-chips').or(page.getByTestId('council-chips'))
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

  test(`each council lists its own proposals behind the test note (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/community', { theme, viewport })
    const main = page.getByRole('main')
    await expect(main.getByRole('note')).toContainText('Test council. One person runs every seat.')
    await expect(main.getByRole('tab', { name: /Open\s*2/ })).toBeVisible()
    await expect(main.getByText('Your vote is needed')).toBeVisible()
    await expect(main).not.toContainText(/did:/)
    await noSideScroll(page)
    await main.getByRole('tab', { name: /Rejected/ }).click()
    await expect(main.getByText('Lower the JavaScript fundamentals pass mark to 50%')).toBeVisible()

    await main.getByRole('radio', { name: /Languages/ }).click()
    await expect(main.getByText('No proposals yet')).toBeVisible()
    await expect(main.getByRole('button', { name: 'Start a proposal' })).toBeVisible()
    await noSideScroll(page)
  })

  test(`council members, rules and set-up fit the screen (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/community/council', { theme, viewport })
    const main = page.getByRole('main')
    await expect(main.getByText('Seat 1 · signs results')).toBeVisible()
    await expect(main.getByText('Discussion lasts 2 days, then voting up to 3 days.')).toBeVisible()
    await noSideScroll(page)
    await openShell(page, '/community/setup', { theme, viewport, extra: '&council=none' })
    await expect(main.getByText('Council · seat 5')).toBeVisible()
    await noSideScroll(page)
  })
}

test('a member votes once, and seat 1 signs the result', async ({ page }) => {
  await openShell(page, '/community/proposals/p-ownership', { viewport: DESKTOP })
  const main = page.getByRole('main')
  await expect(main.getByText('Signed as Ravi Kumar.')).toBeVisible()
  await main.getByRole('radio', { name: 'For' }).click()
  await main.getByRole('button', { name: 'Cast vote' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog).toContainText('Cast a “For” vote?')
  await dialog.getByRole('button', { name: 'Cast vote' }).click()
  await expect(main.getByRole('heading', { name: 'Waiting for the result' })).toBeVisible()
  await expect(main.getByText(/Amara Okafor signs the result/)).toBeVisible()
  await expect(main.getByRole('button', { name: 'Cast vote' })).toHaveCount(0)
})

test('opening the app as seat 1 signs a finished vote', async ({ page }) => {
  await openShell(page, '/community/proposals/p-bayes', { viewport: PHONE, extra: '&council=signer' })
  const main = page.getByRole('main')
  await expect(main.getByText('Passed 3–0')).toBeVisible()
  await expect(main.getByText('The new entry is in the skill map of everyone who follows this council.')).toBeVisible()
  await expect(main.getByText('Did not vote')).toHaveCount(2)
  await expect(main.getByText('2 abstain')).toBeVisible()
})

test('people off the council follow it, read and discuss, but cannot vote or propose', async ({ page }) => {
  await openShell(page, '/community/council', { viewport: PHONE, extra: '&council=author' })
  const main = page.getByRole('main')
  await expect(main.getByText('You are not on the council.')).toBeVisible()
  await main.getByRole('button', { name: 'Follow council' }).click()
  await expect(main.getByRole('button', { name: 'Stop following' })).toBeVisible()
  await navigateShell(page, '/community/proposals/p-ownership')
  await expect(main.getByText(/Only council members vote/)).toBeVisible()
  await expect(main.getByRole('button', { name: 'Cast vote' })).toHaveCount(0)
  await main.getByRole('textbox', { name: 'Comment' }).fill('A question from off the council')
  await main.getByRole('button', { name: 'Comment', exact: true }).click()
  await expect(main.getByText('A question from off the council')).toBeVisible()
  await navigateShell(page, '/community/proposals/new')
  await expect(main.getByText('Only council members propose')).toBeVisible()
})

test('a member proposes a pass-mark change, then opens voting early', async ({ page }) => {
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
  await main.getByRole('button', { name: 'Open voting now' }).click()
  await expect(main.getByRole('radio', { name: 'For' })).toBeVisible()
})

test('setting up creates the seven people and leads to the profile picker', async ({ page }) => {
  await openShell(page, '/community', { viewport: PHONE, extra: '&council=none' })
  const main = page.getByRole('main')
  await main.getByRole('button', { name: 'Set up test councils' }).click()
  const create = main.getByRole('button', { name: 'Create profiles and councils' })
  await expect(create).toBeDisabled()
  await main.getByLabel('Password for all seven').fill('correct horse battery')
  await create.click()
  await expect(main.getByText('Seven profiles are ready')).toBeVisible()
  await expect(main.getByRole('button', { name: 'Choose a profile' })).toBeVisible()
})

test('removing a council takes it off this profile only', async ({ page }) => {
  await openShell(page, '/community/council?council=lang', { viewport: DESKTOP })
  const main = page.getByRole('main')
  await main.getByRole('button', { name: 'Remove from this profile' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Remove from this profile' }).click()
  await expect(main.getByRole('radio', { name: /Computer Science/ })).toBeVisible()
  await expect(main.getByRole('radio', { name: /Languages/ })).toHaveCount(0)
})
