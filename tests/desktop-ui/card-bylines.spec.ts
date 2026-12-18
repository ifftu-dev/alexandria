import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, openShell } from './appShellHelpers'

// Content cards credit their people by name: the course owner and
// co-instructors, the discussion author, the classroom owner and moderators,
// and a call's host and guests. Unnamed people get a neutral label, never an
// identifier.

const PHONE = { width: 360, height: 780 }
const DESKTOP = { width: 1280, height: 800 }

const bylines = (page: Page) => page.getByTestId('person-byline')

async function expectNoIdentifiers(page: Page) {
  await expect(page.locator('main')).not.toContainText(/did:|stake[-_]/)
}

/** Every byline stays inside the box that holds it, truncating rather than spilling. */
async function expectBylinesFit(page: Page) {
  const spills = await page.getByTestId('person-byline').evaluateAll(nodes => nodes
    .filter(node => {
      const own = node.getBoundingClientRect()
      const parent = node.parentElement?.getBoundingClientRect()
      return own.width > 0 && !!parent && (own.right > parent.right + 1 || own.left < parent.left - 1)
    })
    .map(node => node.textContent))
  expect(spills).toEqual([])
}

for (const theme of THEMES) for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test(`Home and the catalog name each course's teaching team (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/home', { theme, viewport })
    const sorting = page.getByTestId('home-learning-card').filter({ hasText: 'Sorting algorithms' }).first()
    await expect(sorting.getByTestId('person-byline')).toContainText('Fixture instructor and Tom Lee')
    const graphs = page.getByTestId('home-learning-card').filter({ hasText: 'Graph search' }).first()
    await expect(graphs.getByTestId('person-byline')).toContainText('Fixture instructor +3')
    await expect(graphs.getByTestId('person-byline')).toHaveAttribute('title', 'Taught by Fixture instructor, Tom Lee, @kim and Instructor')
    await expectNoIdentifiers(page)
    await expectBylinesFit(page)

    await openShell(page, '/courses', { theme, viewport })
    const card = bylines(page).filter({ hasText: 'Fixture instructor +3' }).first()
    await expect(card).toBeVisible()
    await expect(card).toHaveAttribute('aria-label', 'Taught by Fixture instructor, Tom Lee, @kim and Instructor')
    await expectNoIdentifiers(page)
    await expectBylinesFit(page)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })

  test(`discussions name their authors, keep "You" for your own and never show a DID (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/discussions', { theme, viewport })
    const thread = (title: string) => page.locator('article').filter({ hasText: title })
    await expect(thread('Which sort for nearly sorted data?').getByTestId('person-byline')).toContainText('Tom Lee')
    await expect(thread('My notes on merge sort')).toContainText('You')
    await expect(thread('My notes on merge sort').getByTestId('person-byline')).toHaveCount(0)
    await expect(thread('Heaps in practice').getByTestId('person-byline')).toContainText('Author')
    await expectNoIdentifiers(page)
    await expectBylinesFit(page)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })

  test(`classroom cards name the owner and moderators (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/classrooms', { theme, viewport })
    const card = page.getByTestId('classroom-card').first()
    await expect(card.getByTestId('person-byline')).toContainText('Fixture instructor and Tom Lee')
    await expect(card.getByTestId('person-byline')).toHaveAttribute('title', 'Run by Fixture instructor and Tom Lee')
    await expectNoIdentifiers(page)
    await expectBylinesFit(page)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })

  test(`tutoring names the host and who came (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, '/tutoring', { theme, viewport })
    await expect(bylines(page).filter({ hasText: 'Host: Fixture instructor' })).toBeVisible()
    const past = bylines(page).filter({ hasText: 'Host: Tom Lee' })
    await expect(past).toContainText('Host: Tom Lee · with Asha and Ravi')
    await expect(past).toHaveAttribute('title', 'Hosted by Tom Lee; With Asha and Ravi')
    await expectNoIdentifiers(page)
    await expectBylinesFit(page)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })
}

const currentPath = (page: Page) =>
  page.evaluate(() => (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path())

test('a linked byline opens the lead profile; an unlinked one leaves the click to its card', async ({ page }) => {
  await openShell(page, '/courses', { viewport: DESKTOP })
  await bylines(page).filter({ hasText: 'Fixture instructor +3' }).first().click()
  await expect.poll(() => currentPath(page)).toBe('/u/did:fixture:instructor')

  await openShell(page, '/classrooms', { viewport: DESKTOP })
  await page.getByTestId('classroom-card').first().getByTestId('person-byline').click()
  await expect.poll(() => currentPath(page)).toBe('/classrooms/classroom-fixture')
})
