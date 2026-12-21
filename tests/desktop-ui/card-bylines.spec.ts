import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, navigateShell, openShell } from './appShellHelpers'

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
    const lead = sorting.getByRole('link', { name: 'Taught by Fixture instructor', exact: true })
    await expect(lead).toBeVisible()
    await expect(sorting.getByRole('link', { name: 'Taught by Fixture instructor (avatar)' }).locator('svg')).toBeVisible()
    await expect(sorting.getByRole('button', { name: 'Taught by Tom Lee' })).toHaveText('+1')
    const graphs = page.getByTestId('home-learning-card').filter({ hasText: 'Graph search' }).first()
    const more = graphs.getByRole('button', { name: 'Taught by Tom Lee, @kim and Instructor' })
    await expect(more).toHaveText('+3')
    await expect(more).toHaveAttribute('aria-expanded', 'false')
    await more.click()
    await expect(more).toHaveAttribute('aria-expanded', 'true')
    await expect(graphs.getByRole('link', { name: 'Taught by Tom Lee', exact: true })).toBeVisible()
    await expect(graphs.getByRole('link', { name: 'Taught by @kim', exact: true })).toBeVisible()
    await expect(graphs.getByRole('link', { name: 'Taught by Instructor', exact: true })).toBeVisible()
    await expectNoIdentifiers(page)
    await expectBylinesFit(page)

    await openShell(page, '/courses', { theme, viewport })
    const catalogCard = page.locator('article').filter({ has: page.getByRole('link', { name: 'Graph search', exact: true }) })
    await expect(catalogCard.getByRole('link', { name: 'Taught by Fixture instructor', exact: true })).toBeVisible()
    await expect(catalogCard.getByRole('link', { name: 'Taught by Fixture instructor (avatar)', exact: true })).toBeVisible()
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
  const lead = card.getByRole('link', { name: 'Taught by Fixture instructor', exact: true })
  await lead.focus()
  await expect(lead).toBeFocused()
  await lead.press('Enter')
  await expect(page.getByRole('heading', { name: 'Fixture instructor' })).toBeVisible()
  await expect(page.getByRole('link', { name: 'Sorting algorithms', exact: true })).toBeVisible()

  await openShell(page, '/home', { viewport: DESKTOP })
  await card.getByRole('button', { name: 'Taught by Tom Lee' }).press('Space')
  await card.getByRole('link', { name: 'Taught by Tom Lee (avatar)', exact: true }).press('Enter')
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

test('a seeded tutorial opens the credited teaching profile from its Home card', async ({ page }) => {
  await openShell(page, '/home', { viewport: DESKTOP, extra: '&teachingSeeds' })
  const tutorial = page.getByTestId('home-learning-card').filter({ hasText: 'Recursion in ten minutes' }).first()
  await expect(tutorial).toBeVisible()
  const ownCourse = page.getByTestId('home-learning-card').filter({ hasText: 'Sorting algorithms' }).first()
  await expect(ownCourse.getByRole('link', { name: 'Taught by You', exact: true })).toBeVisible()
  // Same display name, different DID.
  const otherCourse = page.getByTestId('home-learning-card').filter({ hasText: 'Graph search' }).first()
  await expect(otherCourse.getByRole('link', { name: 'Taught by Fixture instructor', exact: true })).toBeVisible()
  await ownCourse.getByRole('button', { name: 'Taught by Amara Okafor' }).click()
  await expect(ownCourse.getByRole('link', { name: 'Taught by Amara Okafor (avatar)', exact: true })).toBeVisible()
  await tutorial.getByRole('link', { name: 'Taught by @ravi_k (avatar)', exact: true }).click()
  await expect.poll(() => currentPath(page)).toBe('/u/did%3Aexample%3Aalexandria-dev-seed-ravi/teaching')
  await expect(page.getByRole('heading', { name: 'ravi_k' })).toBeVisible()
  await page.getByRole('link', { name: 'Recursion in ten minutes', exact: true }).click()
  await expect.poll(() => currentPath(page)).toMatch(/^\/learn\/tutorial-recursion(?:\?|$)/)
  await page.goBack()
  await expect(page.getByRole('heading', { name: 'ravi_k' })).toBeVisible()
  await page.getByRole('button', { name: /Back/ }).click()
  await expect.poll(() => currentPath(page)).toBe('/home')
})

for (const viewport of [DESKTOP, PHONE]) {
  test(`your own name and avatar open your profile as lead and co-instructor (${viewport.width}px)`, async ({ page }) => {
    const ownCourse = () => page.getByTestId('home-learning-card').filter({ hasText: 'Sorting algorithms' }).first()
    const tutorial = () => page.getByTestId('home-learning-card').filter({ hasText: 'Recursion in ten minutes' }).first()
    await openShell(page, '/home', { viewport, extra: '&teachingSeeds' })
    await expect(ownCourse().getByRole('link', { name: 'Taught by You', exact: true })).toHaveAttribute('href', '#/profile')
    await expect(ownCourse().getByRole('link', { name: 'Taught by You (avatar)', exact: true })).toHaveAttribute('href', '#/profile')
    // Other people keep their public teaching page.
    await ownCourse().getByRole('button', { name: 'Taught by Amara Okafor' }).click()
    await expect(ownCourse().getByRole('link', { name: 'Taught by Amara Okafor', exact: true }))
      .toHaveAttribute('href', '#/u/did%3Aexample%3Aalexandria-dev-seed-amara/teaching')
    await ownCourse().getByRole('link', { name: 'Taught by You (avatar)', exact: true }).click()
    await expect.poll(() => currentPath(page)).toBe('/profile')

    await openShell(page, '/home', { viewport, extra: '&teachingSeeds' })
    await tutorial().getByRole('button', { name: 'Taught by You' }).click()
    await expect(tutorial().getByRole('link', { name: 'Taught by You (avatar)', exact: true })).toHaveAttribute('href', '#/profile')
    await tutorial().getByRole('link', { name: 'Taught by You', exact: true }).click()
    await expect.poll(() => currentPath(page)).toBe('/profile')
    await expectNoIdentifiers(page)
  })
}

test('teaching profile clears private drafts and distinguishes loading, failure and empty results', async ({ page }) => {
  await openShell(page, '/home', { viewport: DESKTOP, extra: '&teachingSeeds' })
  const loadingNavigation = navigateShell(page, '/u/did%3Afixture%3Aunavailable/teaching')
  await expect(page.getByRole('status').filter({ hasText: 'Loading profile' })).toBeVisible()
  await loadingNavigation
  await expect(page.getByRole('alert')).toContainText('Course release unavailable')
  await navigateShell(page, '/u/did%3Afixture%3Amotion/teaching')
  await expect(page.getByText('No published courses to show')).toBeVisible()
  await expect(page.getByRole('link', { name: 'Sorting algorithms', exact: true })).toHaveCount(0)
})


for (const theme of THEMES) {
  test(`classroom initials meet AA contrast at rest and when highlighted (${theme})`, async ({ page }) => {
    await openShell(page, '/classrooms', { viewport: DESKTOP, theme })
    const section = page.locator('aside [data-tour="section-classrooms"]')
    const expand = section.getByRole('button', { name: 'Classrooms', exact: true, expanded: false })
    if (await expand.count()) await expand.click()
    const classroom = section.getByRole('button', { name: /Algorithms club/ })
    const avatar = classroom.locator('.sb-avatar')
    await expect(avatar).toHaveText('A')

    async function contrastByAccent() {
      return avatar.evaluate(element => {
        const canvas = document.createElement('canvas')
        canvas.width = canvas.height = 1
        const context = canvas.getContext('2d')!
        const luminance = (color: string) => {
          context.fillStyle = color
          context.fillRect(0, 0, 1, 1)
          const channels = Array.from(context.getImageData(0, 0, 1, 1).data.slice(0, 3), value => {
            const srgb = value / 255
            return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4
          })
          return channels[0]! * 0.2126 + channels[1]! * 0.7152 + channels[2]! * 0.0722
        }
        return Object.fromEntries(['indigo', 'lime', 'magenta', 'electric', 'orange', 'black'].map(accent => {
          document.documentElement.dataset.accent = accent
          const style = getComputedStyle(element)
          const colors = [luminance(style.color), luminance(style.backgroundColor)]
          return [accent, (Math.max(...colors) + 0.05) / (Math.min(...colors) + 0.05)]
        }))
      })
    }

    for (const ratio of Object.values(await contrastByAccent())) expect(ratio).toBeGreaterThanOrEqual(4.5)
    await classroom.hover()
    for (const ratio of Object.values(await contrastByAccent())) expect(ratio).toBeGreaterThanOrEqual(4.5)
    await classroom.click()
    await expect(classroom).toHaveAttribute('aria-current', 'page')
    for (const ratio of Object.values(await contrastByAccent())) expect(ratio).toBeGreaterThanOrEqual(4.5)
  })
}
