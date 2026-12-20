import { expect, test, type Page } from '@playwright/test'

// Review, endorsement and people-search screens name people instead of
// printing their DIDs, at phone and desktop width.
const VIEWPORTS = [{ width: 360, height: 780 }, { width: 1280, height: 860 }] as const

async function noSidewaysScroll(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1)
}

/** The instructor review fixture (`reviewBackend.ts`) as the course author. */
async function openReview(page: Page, viewport: { width: number, height: number }, path: string) {
  await page.setViewportSize(viewport)
  await page.addInitScript(() => {
    sessionStorage.setItem('instructor-ui-fixture', 'author')
    sessionStorage.setItem('fixture-theme', 'light')
    sessionStorage.setItem('review-mode', 'instructor')
  })
  await page.route('**/*', route => {
    if (!route.request().isNavigationRequest()) return route.continue()
    return route.fulfill({ contentType: 'text/html', body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><div id="app"></div><script type="module" src="/tests/desktop-ui/main.ts"></script>' })
  })
  await page.goto(path)
}

/** The app shell in instructor mode over `instructorScreensBackend.ts`. */
async function openInstructor(page: Page, viewport: { width: number, height: number }, path: string) {
  await page.setViewportSize(viewport)
  await page.goto(`/tests/desktop-ui/?screen=app-layout&locale=en&theme=light&mode=instructor&call=off&instructorScreens&path=${encodeURIComponent(path)}`)
  await expect(page.getByRole('main').first()).toBeVisible({ timeout: 25_000 })
}

for (const viewport of VIEWPORTS) {
  test.describe(`${viewport.width}px`, () => {
    test('a plugin submission names the learner and its skills', async ({ page }) => {
      await openReview(page, viewport, '/instructor/review/custom')
      await expect(page.getByText('Play the recorded cadence.', { exact: true })).toBeVisible({ timeout: 25_000 })
      await expect(page.getByText('Plugin 2.0.0 · Asha Rao', { exact: true })).toBeVisible()
      await expect(page.getByText('Keep a steady tempo', { exact: true })).toBeVisible()
      await expect(page.locator('main')).not.toContainText('did:')
      await expect(page.locator('main')).not.toContainText('skill-steady-tempo')
      await noSidewaysScroll(page)
    })

    test('an IRL review names the learner', async ({ page }) => {
      await openReview(page, viewport, '/instructor/review/one?course=botany&claim=1')
      await expect(page.getByText('IRL Review 1.2 · Asha Rao', { exact: true })).toBeVisible({ timeout: 25_000 })
      await expect(page.locator('main')).not.toContainText('did:')
      await noSidewaysScroll(page)
    })

    test('an endorsement request leads with the learner and course and keeps exact IDs folded away', async ({ page }) => {
      await openInstructor(page, viewport, '/instructor/inbox')
      const binding = {
        format_version: 1, network_id: 'fixture-network', subject_did: 'did:fixture:asha', course_id: 'c-algo',
        course_document_cid: 'bafyfixturedocument', course_document_version: 3, completion_root: 'ab'.repeat(32),
        evidence: [{ kind: 'assessment', format_version: 1, id: 'attempt-1', digest: 'cd'.repeat(8) }],
      }
      await page.getByLabel('Learner request JSON').fill(JSON.stringify(binding))
      await page.getByRole('button', { name: 'Review request' }).click()
      const facts = page.locator('dl').first()
      await expect(facts).toContainText('Asha Rao')
      await expect(facts).toContainText('Algorithms')
      await expect(facts).toContainText('A different network from this wallet')
      const exact = page.locator('details').filter({ hasText: 'Exact IDs this signature covers' })
      await expect(exact).not.toHaveAttribute('open')
      await expect(page.getByText('did:fixture:asha')).toBeHidden()
      await expect(page.getByText('fixture-network')).toBeHidden()
      await exact.locator('summary').click()
      await expect(exact.getByText('did:fixture:asha')).toBeVisible()
      await expect(exact.getByText('fixture-network')).toBeVisible()
      await noSidewaysScroll(page)
    })

    test('people search asks for the Public ID on a private profile', async ({ page }) => {
      await openInstructor(page, viewport, '/instructor/team?course=c-algo')
      const add = page.getByTestId('team-add')
      const search = page.getByRole('searchbox', { name: 'Find a person' })
      await search.click()
      await expect(add).toContainText('Ask them for the Public ID on their profile')
      await expect(add).not.toContainText('invite link')
      await search.fill('priya')
      await expect(add).toContainText('No public profile for “priya”')
      await expect(add).toContainText('the Public ID on their profile')
      await noSidewaysScroll(page)
    })
  })
}
