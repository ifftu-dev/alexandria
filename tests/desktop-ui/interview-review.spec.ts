import { expect, test, type Page } from '@playwright/test'

const VIEWPORTS = [
  { name: 'phone', width: 390, height: 844 },
  { name: 'small phone', width: 360, height: 800 },
  { name: 'narrow desktop', width: 1100, height: 800 },
  { name: 'desktop', width: 1440, height: 900 },
] as const

const THEMES = ['light', 'dark'] as const

async function openReview(page: Page, query = '') {
  await page.goto(`/tests/desktop-ui/?screen=interview-review${query}`)
  await expect(page.getByRole('heading', { name: 'Engineering Manager · Demo Learner' })).toBeVisible({ timeout: 20_000 })
}

for (const theme of THEMES) {
  for (const viewport of VIEWPORTS) {
    test(`panel review opens on scorecard, pins send bar, and persists sent state on reload (${theme}, ${viewport.width}x${viewport.height})`, async ({ page }) => {
      await page.setViewportSize({ width: viewport.width, height: viewport.height })
      await openReview(page, `&theme=${theme}`)

      // Review tabs expose the ARIA tab role with exactly one tab selected, starting on Scorecard.
      const primaryTablist = page.getByRole('tablist', { name: 'Review sections' })
      const tabs = primaryTablist.getByRole('tab')
      await expect(tabs.first()).toHaveText('Scorecard')
      await expect(tabs.first()).toHaveAttribute('aria-selected', 'true')
      expect(await primaryTablist.locator('[role="tab"][aria-selected="true"]').count()).toBe(1)

      // Scorecard is immediately visible and long enough to scroll.
      const scorecard = page.getByTestId('scorecard')
      await expect(scorecard).toBeVisible()
      const ratingButtons = scorecard.getByRole('group', { name: /Rating for Structured communication/ }).getByRole('button')
      const ratingBox = (await ratingButtons.first().boundingBox())!
      expect(ratingBox.height).toBeGreaterThanOrEqual(44)

      // On desktop the evidence pane sits beside the scorecard; on phone there is no horizontal overflow.
      if (viewport.width >= 1024) {
        const evidence = page.getByTestId('evidence-pane')
        await expect(evidence).toBeVisible()
        const scorecardBox = (await scorecard.boundingBox())!
        const evidenceBox = (await evidence.boundingBox())!
        expect(evidenceBox.x).toBeGreaterThanOrEqual(scorecardBox.x + scorecardBox.width - 1)
        const evidenceTabs = evidence.getByRole('tablist', { name: 'Interview evidence' }).getByRole('tab')
        await expect(evidenceTabs).toHaveCount(4)
      } else {
        await expect(page.getByTestId('evidence-pane')).toBeHidden()
        const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
        expect(overflow).toBeLessThanOrEqual(1)
      }

      // Send bar stays inside the viewport with a long scorecard before and after scrolling.
      const sendBar = page.getByTestId('scorecard-send-bar')
      await expect(sendBar).toBeVisible()
      const initialBarBox = (await sendBar.boundingBox())!
      expect(initialBarBox.y).toBeGreaterThanOrEqual(0)
      expect(initialBarBox.y + initialBarBox.height).toBeLessThanOrEqual(viewport.height + 1)
      if (viewport.width < 768) {
        const nav = (await page.getByRole('navigation').boundingBox())!
        expect(initialBarBox.y + initialBarBox.height).toBeLessThanOrEqual(nav.y + 1)
      }
      expect(initialBarBox.x).toBeGreaterThanOrEqual(0)
      expect(initialBarBox.x + initialBarBox.width).toBeLessThanOrEqual(viewport.width + 1)

      await page.evaluate(() => {
        const main = document.querySelector('main')
        if (main) main.scrollTop = 320
      })
      const scrolledBarBox = (await sendBar.boundingBox())!
      expect(scrolledBarBox.y).toBeGreaterThanOrEqual(0)
      expect(scrolledBarBox.y + scrolledBarBox.height).toBeLessThanOrEqual(viewport.height + 1)

      // Rate, choose recommendation, send, and verify sent state persists across a full page reload.
      await ratingButtons.nth(3).click()
      await expect(ratingButtons.nth(3)).toHaveAttribute('aria-pressed', 'true')
      await scorecard.getByRole('radio', { name: 'Yes', exact: true }).click()
      await page.getByTestId('scorecard-send').click()

      await expect(sendBar).toContainText(/Sent at \d{2}:\d{2}/)
      await expect(page.getByTestId('scorecard-edit-again')).toBeVisible()

      await page.reload()
      await expect(page.getByRole('heading', { name: 'Engineering Manager · Demo Learner' })).toBeVisible()
      await expect(page.getByTestId('scorecard-send-bar')).toContainText(/Sent at \d{2}:\d{2}/)
      await expect(page.getByTestId('scorecard-edit-again')).toBeVisible()
    })
  }
}

test('own interview opens on Summary with no scorecard and arrow keys move tabs', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await openReview(page, '&mode=own&theme=light')

  const tablist = page.getByRole('tablist', { name: 'Review sections' })
  const summaryTab = tablist.getByRole('tab', { name: 'Summary' })
  const transcriptTab = tablist.getByRole('tab', { name: /Transcript/ })
  await expect(summaryTab).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByTestId('scorecard')).toHaveCount(0)

  await summaryTab.focus()
  await page.keyboard.press('ArrowRight')
  await expect(transcriptTab).toHaveAttribute('aria-selected', 'true')
  await expect(summaryTab).toHaveAttribute('aria-selected', 'false')
})
