import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, openShell } from './appShellHelpers'

// Opportunities, an opening and its gap, and the Goals page that holds the
// goal made from it. Fixture: `opportunitiesBackend.ts`.

const PHONE = { width: 360, height: 780 }
const DESKTOP = { width: 1280, height: 800 }

/** Visible controls whose tappable area is under 44px tall. */
async function shortTargets(page: Page, selector: string) {
  return page.locator(selector).evaluateAll(nodes => nodes
    .filter(node => node.getBoundingClientRect().height > 0)
    .filter(node => {
      const own = node.getBoundingClientRect().height
      const hit = parseFloat(getComputedStyle(node, '::after').height) || 0
      return Math.max(own, hit) < 44
    })
    .map(node => node.textContent?.trim()))
}

for (const theme of THEMES) for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test.describe(`${size} ${theme}`, () => {
    test('the list shows opened openings with their verification', async ({ page }) => {
      await openShell(page, '/opportunities', { theme, viewport, opportunities: 'filled' })
      await expect(page.getByTestId('opportunities-page')).toContainText('Founding engineer (Rust, Vue), remote')
      await expect(page.getByTestId('opportunities-page')).toContainText('Closed')
      if (size === 'desktop') await expect(page.getByTestId('opportunities-page')).toContainText('Organisation verified')
      expect(await horizontalOverflow(page)).toEqual({ outside: [], scrollers: [] })
    })

    test('an opening shows the gap worked out on this device', async ({ page }) => {
      await openShell(page, '/opportunities/opp-founding', { theme, viewport, opportunities: 'filled' })
      await expect(page.getByTestId('device-domain-check')).toContainText('Domain checked by this device')
      const gap = page.getByTestId('opportunity-gap')
      await expect(gap).toContainText('3 met')
      await expect(gap).toContainText('2 of 3 met')
      await expect(gap).toContainText('Not in your skill graph')
      expect(await horizontalOverflow(page)).toEqual({ outside: [], scrollers: [] })
    })

    test('the Goals page fits and every control is tappable', async ({ page }) => {
      await openShell(page, '/goals', { theme, viewport, opportunities: 'filled' })
      await expect(page.locator('[data-goal-opening]')).toContainText('From an opening')
      await expect(page.getByTestId('goal-opening-gap')).toBeVisible()
      expect(await horizontalOverflow(page)).toEqual({ outside: [], scrollers: [] })
      expect(await shortTargets(page, 'main button')).toEqual([])
    })
  })
}

test('with nothing opened, the list says how to start', async ({ page }) => {
  await openShell(page, '/opportunities', { viewport: PHONE, opportunities: 'empty' })
  await expect(page.getByTestId('opportunities-empty')).toBeVisible()
})
