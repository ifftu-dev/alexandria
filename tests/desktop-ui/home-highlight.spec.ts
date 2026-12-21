import { expect, test, type Page } from '@playwright/test'
import { openShell } from './appShellHelpers'

// Both top Home panels draw their charts and progress in the chosen highlight
// and follow a change of highlight or theme without a reload.

async function colours(page: Page) {
  return page.evaluate(() => {
    const probe = document.createElement('span')
    probe.style.color = 'var(--app-primary-ink)'
    document.body.append(probe)
    const ink = getComputedStyle(probe).color
    probe.remove()
    const paint = (selector: string, property: 'backgroundColor' | 'stroke') => {
      const element = document.querySelector(selector)
      return element ? getComputedStyle(element)[property] : null
    }
    return {
      ink,
      progress: paint('[data-testid="home-resume"] .resume-fill', 'backgroundColor'),
      ring: paint('[data-testid="home-confidence"] .confidence-fill', 'stroke'),
      bars: paint('.metrics-bars span:not(.metrics-bar-missing)', 'backgroundColor'),
      trend: paint('#home-metrics-details .trend-recent', 'backgroundColor'),
    }
  })
}

test('Home panels follow the highlight and theme live', async ({ page }) => {
  await openShell(page, '/home', { started: true, covers: true, motion: 'off', extra: '&resume' })
  await expect(page.getByTestId('home-resume').locator('.resume-fill')).toBeVisible()
  await page.getByTestId('home-widget-skill_progress').getByRole('button', { name: /details/i }).click()
  await expect(page.locator('#home-metrics-details')).toBeVisible()

  const seen = new Set<string>()
  for (const [accent, dark] of [['lime', false], ['lime', true], ['magenta', false], ['black', true], [null, false]] as const) {
    await page.evaluate(({ accent, dark }) => {
      const root = document.documentElement
      if (accent) root.dataset.accent = accent
      else delete root.dataset.accent
      root.classList.toggle('dark', dark)
    }, { accent, dark })
    // Theme changes may ease colours in, so wait for them to settle.
    await expect.poll(async () => {
      const { ink, ...parts } = await colours(page)
      return Object.entries(parts).filter(([, colour]) => colour !== null && colour !== ink).map(([part]) => part)
    }, { message: `${accent} ${dark}` }).toEqual([])
    const painted = await colours(page)
    expect(painted.progress).not.toBeNull()
    expect(painted.ring ?? painted.bars ?? painted.trend, 'a metrics graphic is drawn').not.toBeNull()
    seen.add(painted.ink)
  }
  expect(seen.size).toBe(5)
})
