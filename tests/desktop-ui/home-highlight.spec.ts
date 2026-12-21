import { expect, test, type Page } from '@playwright/test'
import { openShell } from './appShellHelpers'

// Both top Home panels follow a change of highlight or theme without a reload:
// Metrics draws its charts in the highlight ink on the card, and Continue
// learning is filled solid with the highlight, its text, progress and arrows in
// the highlight foreground and its Resume button inverted.

async function colours(page: Page) {
  return page.evaluate(() => {
    const probe = document.createElement('span')
    probe.style.color = 'var(--app-primary-ink)'
    probe.style.backgroundColor = 'var(--app-primary)'
    document.body.append(probe)
    const { color: ink, backgroundColor: primary } = getComputedStyle(probe)
    probe.remove()
    const paint = (selector: string, property: 'backgroundColor' | 'stroke') => {
      const element = document.querySelector(selector)
      return element ? getComputedStyle(element)[property] : null
    }
    const hero = document.querySelector('[data-testid="home-widget-hero"]')
    const style = (selector: string) => {
      const element = hero?.querySelector(selector)
      return element ? getComputedStyle(element) : null
    }
    const link = style('.resume-link')
    return {
      ink,
      primary,
      panel: {
        fill: hero ? getComputedStyle(hero).backgroundColor : null,
        text: hero ? getComputedStyle(hero).color : null,
        heading: style('#home-continue-heading')?.color ?? null,
        position: style('[data-testid="home-carousel-position"]')?.color ?? null,
        progress: style('.resume-fill')?.backgroundColor ?? null,
        track: style('.resume-track')?.backgroundColor ?? null,
        arrow: style('.slide-arrow')?.backgroundColor ?? null,
        arrowIcon: style('.slide-arrow')?.color ?? null,
        footer: style('.resume-footer')?.color ?? null,
        linkFill: link?.backgroundColor ?? null,
        linkLabel: link?.color ?? null,
      },
      ring: paint('[data-testid="home-confidence"] .confidence-fill', 'stroke'),
      bars: paint('.metrics-bars span:not(.metrics-bar-missing)', 'backgroundColor'),
      trend: paint('#home-metrics-details .trend-recent', 'backgroundColor'),
    }
  })
}

/** Parts not yet painted as expected: Metrics in the ink, Continue learning on the highlight fill. */
function mismatches({ ink, primary, panel, ...metrics }: Awaited<ReturnType<typeof colours>>) {
  const expected: Partial<Record<keyof typeof panel, string | null>> = {
    fill: primary,
    heading: panel.text,
    position: panel.text,
    progress: panel.text,
    arrowIcon: panel.text,
    footer: panel.text,
    linkFill: panel.text,
    linkLabel: panel.fill,
  }
  return [
    ...Object.entries(metrics).filter(([, colour]) => colour !== null && colour !== ink).map(([part]) => part),
    ...Object.entries(expected).filter(([part, colour]) => panel[part as keyof typeof panel] !== colour).map(([part]) => part),
  ]
}

test('Home panels follow the highlight and theme live', async ({ page }) => {
  // Six started courses: beside expanded metrics they stack three at a time, still with arrows.
  await openShell(page, '/home', { started: true, covers: true, motion: 'off', extra: '&resume=6' })
  await expect(page.getByTestId('home-resume').first().locator('.resume-fill')).toBeVisible()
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
    await expect.poll(async () => mismatches(await colours(page)), { message: `${accent} ${dark}` }).toEqual([])
    const painted = await colours(page)
    expect(painted.ring ?? painted.bars ?? painted.trend, 'a metrics graphic is drawn').not.toBeNull()
    const { fill, text, track, arrow } = painted.panel
    expect([track, arrow].every(tint => tint !== null && tint !== fill && tint !== text), 'tracks and arrows are tinted').toBe(true)
    seen.add(`${painted.ink} ${painted.panel.fill}`)
  }
  expect(seen.size).toBe(5)
})
