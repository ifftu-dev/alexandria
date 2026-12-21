import { expect, test, type Locator } from '@playwright/test'
import { THEMES, openShell } from './appShellHelpers'

// A goal card's Bloom steps mark the aim as a hollow step outlined solid in
// the readable highlight ink, on Home (small) and Goals (full size). Earned
// steps stay filled and the current one taller; Bloom steps elsewhere keep
// the dashed aim.

const DESKTOP = { width: 1280, height: 800 }
const PHONE = { width: 360, height: 780 }

async function paint(steps: Locator) {
  return steps.evaluate(root => {
    const ink = getComputedStyle(document.documentElement).getPropertyValue('--app-primary-ink').trim()
    const probe = document.createElement('span')
    probe.style.color = ink
    document.body.append(probe)
    const inkColor = getComputedStyle(probe).color
    probe.remove()
    const read = (el: Element | null) => {
      if (!el) return null
      const s = getComputedStyle(el)
      return { style: s.borderTopStyle, color: s.borderTopColor, fill: s.backgroundColor, height: el.getBoundingClientRect().height }
    }
    return { ink: inkColor, aim: read(root.querySelector('i.aim')), current: read(root.querySelector('i.current')) }
  })
}

for (const theme of THEMES) for (const [size, viewport, platform] of [['desktop', DESKTOP, 'macos'], ['phone', PHONE, 'ios']] as const) {
  test(`goal aim is hollow with a solid highlight border on Home and Goals (${size}, ${theme})`, async ({ page }, info) => {
    for (const [route, scope] of [['/home', 'home-widget-upcoming_deadlines'], ['/goals', null]] as const) {
      await openShell(page, route, { viewport, theme, motion: 'off', extra: `&platform=${platform}` })
      const card = scope
        ? page.getByTestId(scope).locator('[data-bloom-steps]').first()
        : page.locator('[data-goal-card] [data-bloom-steps]').first()
      await expect(card.locator('i.aim')).toHaveCount(1)
      const { ink, aim, current } = await paint(card)
      expect(aim).toMatchObject({ style: 'solid', color: ink, fill: 'rgba(0, 0, 0, 0)' })
      if (current) {
        expect(current.style).toBe('solid')
        expect(current.fill).not.toBe('rgba(0, 0, 0, 0)')
        expect(current.height).toBeGreaterThan(aim!.height)
      }
      await card.scrollIntoViewIfNeeded()
      await card.locator('xpath=ancestor::*[self::button or @data-goal-card][1]').screenshot({ path: info.outputPath(`aim-${route.slice(1)}-${size}-${theme}.png`) })
    }
  })
}

test('Bloom steps outside goal cards keep the dashed aim', async ({ page }) => {
  await openShell(page, '/opportunities/opp-founding', { viewport: DESKTOP, opportunities: 'filled' })
  const gapAim = page.getByTestId('opportunity-gap').locator('[data-bloom-steps] i.aim').first()
  await expect(gapAim).toBeVisible()
  await expect(gapAim).toHaveCSS('border-top-style', 'dashed')
})
