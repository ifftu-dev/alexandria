import { expect, test, type Page } from '@playwright/test'

// The Skills & Credentials page and the Bloom steps that replace level
// badges, inside the real app shell over a learner with earned and
// self-reported skills (`skills=full`) or none (`skills=empty`).

const PHONE = { width: 360, height: 800 }
const DESKTOP = { width: 1280, height: 860 }
const SURFACES = [['phone', PHONE], ['desktop', DESKTOP]] as const
const THEMES = ['light', 'dark'] as const

async function open(page: Page, path: string, { viewport = DESKTOP, theme = 'light', data = 'full' }: { viewport?: { width: number; height: number }; theme?: 'light' | 'dark'; data?: 'full' | 'empty' } = {}) {
  await page.setViewportSize(viewport)
  await page.emulateMedia({ colorScheme: theme })
  await page.goto(`/tests/desktop-ui/?screen=app-layout&locale=en&theme=${theme}&workspace=learn&call=off&skills=${data}&path=${encodeURIComponent(path)}`)
  await expect(page.getByRole('main').first()).toBeVisible()
  await expect.poll(() => page.locator('html').evaluate(el => el.classList.contains('dark'))).toBe(theme === 'dark')
}
const tab = (page: Page, name: string) => page.getByRole('tab', { name: new RegExp(`^${name}\\b`) })
/** How far the page scrolls sideways or down inside the shell's scroll container. */
const overflow = (page: Page) => page.getByRole('main').first().evaluate(main => ({
  x: document.documentElement.scrollWidth - window.innerWidth,
  y: main.scrollHeight - main.clientHeight,
}))

for (const [surface, viewport] of SURFACES) {
  for (const theme of THEMES) {
    test(`${surface} ${theme}: four tabs with counts, a summary and one next step`, async ({ page }) => {
      await open(page, '/skills', { viewport, theme })
      await expect(page.getByRole('tablist')).toBeVisible()
      await expect(tab(page, 'My skills')).toHaveAttribute('aria-selected', 'true')
      await expect(tab(page, 'My skills')).toContainText('8')
      await expect(tab(page, 'Credentials')).toContainText('8')
      await expect(page.getByRole('tab', { name: 'Graph', exact: true })).toBeVisible()
      await expect(tab(page, 'Browse')).toBeVisible()
      const summary = page.locator('.skills-summary')
      await expect(summary.getByRole('button')).toHaveCount(4)
      await expect(summary).toContainText('Verified')
      const next = page.getByTestId('skills-next-step')
      await expect(next).toContainText('Verify CI/CD Pipelines')
      await expect(next.getByRole('button', { name: 'Take the assessment' })).toBeVisible()
      // Phone: the top bar names the page, so the page heading is not repeated.
      const heading = page.getByRole('main').getByRole('heading', { level: 1, name: 'Skills & Credentials' })
      if (surface === 'phone') {
        await expect(page.getByRole('banner').getByRole('heading', { level: 1, name: 'Skills', exact: true })).toBeVisible()
        await expect(page.getByRole('heading', { level: 1 })).toHaveCount(1)
        await expect(heading).toHaveCount(0)
      } else {
        await expect(heading).toBeVisible()
      }
      expect((await overflow(page)).x).toBeLessThanOrEqual(0)
      // The summary gives the Graph tab the screen.
      await page.getByRole('tab', { name: 'Graph', exact: true }).click()
      await expect(summary).toHaveCount(0)
      await expect(next).toHaveCount(0)
    })

    test(`${surface} ${theme}: My skills cards say Verified or Self-reported and show Bloom steps, not a score`, async ({ page }) => {
      await open(page, '/skills', { viewport, theme })
      const card = (name: string) => page.getByRole('article').filter({ has: page.getByRole('heading', { name, exact: true }) })
      await expect(page.getByRole('article')).toHaveCount(8)
      await expect(card('Sorting Algorithms')).toContainText('Verified')
      await expect(card('Sorting Algorithms').locator('[data-bloom-steps]')).toHaveAttribute('aria-label', 'Bloom level Evaluate, step 5 of 6')
      await expect(card('SQL')).toContainText('Self-reported')
      // Below its aim, the card names the aim and dashes its step.
      await expect(card('SQL').locator('[data-bloom-steps]')).toHaveAttribute('aria-label', /Remember, step 1 of 6\. This skill aims for Apply/)
      await expect(card('SQL').locator('[data-bloom-steps] i.aim')).toHaveCount(1)
      await expect(page.getByRole('main')).not.toContainText(/Score \d\/5/)
      await expect(page.getByRole('article').locator('svg circle')).toHaveCount(0)
      await page.getByRole('button', { name: 'Self-reported', exact: true }).click()
      await expect(page.getByRole('article')).toHaveCount(2)
      await page.getByRole('button', { name: 'Verified', exact: true }).click()
      await expect(page.getByRole('article')).toHaveCount(6)
      await card('SQL').or(card('Big-O Analysis')).first().getByRole('button', { name: /Evidence for/ }).click()
      await expect(page.getByRole('dialog')).toBeVisible()
      expect((await overflow(page)).x).toBeLessThanOrEqual(0)
    })

    test(`${surface} ${theme}: one row per credential, issuers named and never by address`, async ({ page }) => {
      await open(page, '/skills', { viewport, theme })
      await tab(page, 'Credentials').click()
      const rows = page.locator('.cred-row')
      await expect(rows).toHaveCount(8)
      await expect(rows.filter({ hasText: 'Web Accessibility' })).toContainText('Northwind Academy')
      await expect(rows.filter({ hasText: 'CI/CD Pipelines' })).toContainText('You')
      await expect(rows.filter({ hasText: 'HTML & CSS' })).toContainText('Unnamed issuer')
      await expect(page.getByRole('main')).not.toContainText('did:')
      await expect(rows.first().locator('[data-bloom-steps]')).toBeVisible()
      expect((await overflow(page)).x).toBeLessThanOrEqual(0)
    })

    test(`${surface} ${theme}: the graph fills one screen without page scroll or zoom buttons`, async ({ page }) => {
      await open(page, '/skills', { viewport, theme })
      await page.getByRole('tab', { name: 'Graph', exact: true }).click()
      const map = page.getByRole('group', { name: 'Skill map' })
      await expect(map).toBeVisible()
      await expect.poll(async () => (await overflow(page)).y).toBeLessThanOrEqual(0)
      expect((await overflow(page)).x).toBeLessThanOrEqual(0)
      await expect(page.getByRole('button', { name: /^(Zoom in|Zoom out|\+|−|-)$/ })).toHaveCount(0)
      const list = page.locator('.atlas-list')
      const mapBox = (await map.boundingBox())!
      const listBox = (await list.boundingBox())!
      if (surface === 'desktop') {
        // The list sits beside the graph.
        expect(listBox.x + listBox.width).toBeLessThanOrEqual(mapBox.x + 1)
        expect(Math.abs(listBox.y - mapBox.y)).toBeLessThan(mapBox.height / 2)
      } else {
        // The list is a bottom sheet over the graph, closed until opened.
        await expect(list).not.toHaveAttribute('open', '')
        expect(listBox.y + listBox.height).toBeGreaterThan(mapBox.y + mapBox.height - 80)
        expect(listBox.x).toBeGreaterThanOrEqual(mapBox.x)
        expect(listBox.x + listBox.width).toBeLessThanOrEqual(mapBox.x + mapBox.width)
      }
      // Search jumps to a skill and the floating inspector shows its Bloom steps.
      await page.getByRole('combobox', { name: 'Search all skills' }).fill('Sorting')
      if (surface === 'phone') await list.locator('summary').click()
      await page.getByRole('list', { name: 'Full-label skill list' }).getByRole('button').first().click()
      const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
      await expect(inspector.getByRole('heading', { level: 2 })).toHaveText('Sorting Algorithms')
      await expect(inspector.locator('[data-bloom-steps]')).toHaveAttribute('aria-label', /Evaluate, step 5 of 6/)
      if (surface === 'phone') {
        // A shorter inspector leaves the selected skill in view above it.
        const inspectorBox = (await inspector.boundingBox())!
        expect(inspectorBox.height).toBeLessThan(PHONE.height * 0.4)
      }
      await expect.poll(async () => (await overflow(page)).y).toBeLessThanOrEqual(0)
    })
  }
}

test('an empty profile says it has no skills and offers a first step', async ({ page }) => {
  await open(page, '/skills', { viewport: PHONE, data: 'empty' })
  await expect(page.getByText('No skills yet', { exact: true })).toBeVisible()
  await expect(page.getByTestId('skills-next-step')).toContainText('Add your first skill')
  await expect(page.getByRole('button', { name: 'Share', exact: true })).toBeDisabled()
})

test('Bloom steps replace the goal ring on Home and Goals, keeping the skill count', async ({ page }) => {
  await open(page, '/home')
  await expect(page.getByRole('main').getByText('Goal skill: SQL')).toBeVisible()
  await expect(page.getByRole('main').getByText(/1 of 3 skills/)).toBeVisible()
  await expect(page.getByRole('main').locator('[data-bloom-steps]').first()).toBeVisible()
  await open(page, '/goals')
  await expect(page.getByRole('main').getByText('Goal skill: CI/CD Pipelines')).toBeVisible()
  await expect(page.getByRole('main').locator('circle')).toHaveCount(0)
})

for (const [surface, viewport] of SURFACES) {
  test(`goal path steps open their skill from Home and Goals on ${surface}`, async ({ page }) => {
    await open(page, '/home', { viewport })
    const goals = page.getByTestId('home-widget-upcoming_deadlines')
    await goals.getByRole('button', { name: /Front-end developer/ }).click()
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByRole('heading', { name: 'Front-end developer' })).toBeVisible()
    const skill = page.getByRole('link', { name: 'TypeScript', exact: true })
    const bloom = dialog.getByRole('listitem').filter({ has: skill }).getByRole('img')
    await bloom.scrollIntoViewIfNeeded()
    const indicator = (await bloom.boundingBox())!
    await page.mouse.click(indicator.x + indicator.width / 2, indicator.y + indicator.height / 2)
    await expect(page).toHaveURL(/#\/skills\/skill_typescript$/)
    await expect(dialog).toBeHidden()
    await expect(page.getByRole('heading', { name: 'TypeScript', exact: true })).toBeVisible()

    await page.goBack()
    await expect(goals.getByRole('button', { name: /Front-end developer/ })).toBeVisible()
    await expect(dialog).toBeHidden()
    await goals.getByRole('button', { name: /Data engineer/ }).click()
    await dialog.getByRole('link', { name: 'Sorting algorithms', exact: true }).click()
    await expect(page).toHaveURL(/#\/learn\/course-sorting(?:\?|$)/)
    await expect(dialog).toBeHidden()

    await open(page, '/goals', { viewport })
    const goal = page.locator('[data-goal-card]').filter({ hasText: 'DevOps basics' })
    await goal.getByRole('button', { name: 'View path' }).click()
    await goal.getByRole('link', { name: 'CI/CD Pipelines' }).press('Enter')
    await expect(page).toHaveURL(/#\/skills\/skill_ci_cd$/)

    await open(page, '/goals', { viewport })
    await goal.getByRole('button', { name: 'View path' }).click()
    await goal.getByRole('link', { name: 'Assess', exact: true }).click()
    await expect(page).toHaveURL(/#\/assessment\/skill_ci_cd$/)
  })
}

test('the skill page shows the learner\'s level with the way to the next one', async ({ page }) => {
  await open(page, '/skills/skill_ci_cd', { viewport: PHONE, theme: 'dark' })
  const level = page.getByTestId('skill-your-level')
  await expect(level.locator('[data-bloom-steps]').first()).toHaveAttribute('aria-label', /Understand, step 2 of 6\. This skill aims for Apply/)
  await expect(level.getByRole('button', { name: 'Assess for the next level' })).toBeVisible()
  expect((await overflow(page)).x).toBeLessThanOrEqual(0)
})

test('the profile lists the learner\'s skills for the talent index instead of saying there are none', async ({ page }) => {
  await open(page, '/profile', { viewport: PHONE })
  await expect(page.getByTestId('listing-availability')).toContainText('No Alexandria Cloud is set up')
  await expect(page.getByRole('button', { name: 'Publish now' })).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Save choices' })).toBeEnabled()
  await expect(page.getByText('Skills employers could find you by')).toBeVisible()
  await expect(page.getByRole('checkbox', { name: /Sorting Algorithms/ })).toBeVisible()
  await expect(page.getByText(/don.t have any (verified )?skills/)).toHaveCount(0)
  // Level names are capitalised wherever they are written.
  await expect(page.locator('.skill-chip').first().locator('[data-bloom-steps] b')).toHaveText(/^[A-Z][a-z]+$/)
})
