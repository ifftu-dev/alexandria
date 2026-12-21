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
    const lead = sorting.getByRole('link', { name: 'Taught by Fixture instructor' })
    await expect(lead).toBeVisible()
    await expect(lead.locator('svg.person-byline__folio')).toBeVisible()
    await expect(sorting.getByRole('button', { name: 'Taught by Tom Lee' })).toHaveText('+1')
    const graphs = page.getByTestId('home-learning-card').filter({ hasText: 'Graph search' }).first()
    const more = graphs.getByRole('button', { name: 'Taught by Tom Lee, @kim and Instructor' })
    await expect(more).toHaveText('+3')
    await expect(more).toHaveAttribute('aria-expanded', 'false')
    await more.click()
    await expect(more).toHaveAttribute('aria-expanded', 'true')
    await expect(graphs.getByRole('link', { name: 'Taught by Tom Lee' })).toBeVisible()
    await expect(graphs.getByRole('link', { name: 'Taught by @kim' })).toBeVisible()
    await expect(graphs.getByRole('link', { name: 'Taught by Instructor', exact: true })).toBeVisible()
    await expectNoIdentifiers(page)
    await expectBylinesFit(page)

    await openShell(page, '/courses', { theme, viewport })
    const catalogCard = page.locator('article').filter({ has: page.getByRole('link', { name: 'Graph search', exact: true }) })
    await expect(catalogCard.getByRole('link', { name: 'Taught by Fixture instructor' })).toBeVisible()
    await expect(catalogCard.getByRole('button', { name: 'Taught by Tom Lee, @kim and Instructor' })).toHaveText('+3')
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

test('course and instructor links are separate keyboard targets', async ({ page }) => {
  await openShell(page, '/home', { viewport: DESKTOP })
  const card = page.getByTestId('home-learning-card').filter({ hasText: 'Sorting algorithms' }).first()
  const course = card.getByRole('link', { name: 'Sorting algorithms', exact: true })
  const lead = card.getByRole('link', { name: 'Taught by Fixture instructor' })
  await lead.focus()
  await expect(lead).toBeFocused()
  await lead.press('Enter')
  await expect(page.getByRole('heading', { name: 'Fixture instructor' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Sorting algorithms', exact: true })).toBeVisible()

  await openShell(page, '/home', { viewport: DESKTOP })
  await card.getByRole('button', { name: 'Taught by Tom Lee' }).press('Space')
  await card.getByRole('link', { name: 'Taught by Tom Lee' }).press('Enter')
  await expect(page.getByRole('heading', { name: 'Tom Lee' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Graph search', exact: true })).toBeVisible()
  await expect(page.getByRole('heading', { name: 'Public skill graph' })).toHaveCount(0)
  await expect(page.getByRole('link', { name: 'Recursion in ten minutes', exact: true })).toHaveCount(0)

  await openShell(page, '/home', { viewport: DESKTOP })
  await course.press('Enter')
  await expect.poll(() => currentPath(page)).toMatch(/^\/learn\/course-sorting(?:\?|$)/)

  await openShell(page, '/home', { viewport: DESKTOP })
  await card.click({ position: { x: 20, y: 20 } })
  await expect.poll(() => currentPath(page)).toMatch(/^\/learn\/course-sorting(?:\?|$)/)
})

test('an unlinked classroom byline leaves the click to its card', async ({ page }) => {
  await openShell(page, '/classrooms', { viewport: DESKTOP })
  await page.getByTestId('classroom-card').first().getByTestId('person-byline').click()
  await expect.poll(() => currentPath(page)).toBe('/classrooms/classroom-fixture')
})
