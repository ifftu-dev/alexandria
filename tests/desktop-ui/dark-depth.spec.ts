import { expect, test, type Locator, type Page } from '@playwright/test'
import { PNG } from 'pngjs'
import { navigateShell, openShell, pickOption } from './appShellHelpers'
import { contrast, expectDialogStandsOff, pixel } from './dialogElevation'

// Dark mode has two depths: near-black cards on black ("Pitch"), or everything
// on black with hairlines ("Full black", `ui.dark_depth`). Cards and dialogs
// keep an edge you can see in both.

const PHONE = { width: 390, height: 844 }
const DESKTOP = { width: 1280, height: 800 }

/** A quiet hairline, well short of a dialog's 3:1, but one the eye finds: #222 on black is 1.32. */
const MIN_EDGE = 1.25
/** At the Pitch depth a card without a border is told apart by its lighter fill: #141414 on black is 1.14. */
const MIN_FILL_EDGE = 1.1

/** The strongest contrast with the page found across an element's left edge, from rendered pixels. */
async function edgeAgainstPage(page: Page, target: Locator): Promise<number> {
  await target.scrollIntoViewIfNeeded()
  const box = (await target.boundingBox())!
  // A few pixels either side of the edge, at mid-height: clear of the corners.
  const clip = { x: Math.floor(box.x) - 4, y: Math.round(box.y + box.height / 2), width: 8, height: 1 }
  const strip = PNG.sync.read(await page.screenshot({ animations: 'disabled', clip }))
  const outside = pixel(strip, 0, 0)
  expect(outside, 'the page itself is black').toEqual([0, 0, 0])
  return Math.max(...Array.from({ length: strip.width }, (_, x) => contrast(pixel(strip, x, 0), outside)))
}

for (const [name, viewport] of [['phone', PHONE], ['desktop', DESKTOP]] as const) {
  test(`Full black is chosen under Personalization, Look, and saved (${name})`, async ({ page }) => {
    await openShell(page, '/settings/personalization', { theme: 'dark', viewport, persistSettings: true })
    const root = page.locator('html')
    await expect(page.getByRole('tab', { name: 'Look' })).toHaveAttribute('aria-selected', 'true')
    const pitch = page.getByTestId('appearance-depth-pitch')
    const black = page.getByTestId('appearance-depth-black')
    await expect(pitch).toBeChecked()
    await expect(root).not.toHaveAttribute('data-depth', /./)

    await pickOption(black)
    await expect(root).toHaveAttribute('data-depth', 'black')
    await expect.poll(() => page.evaluate(() => JSON.parse(sessionStorage.getItem('alexandria-fixture-settings') ?? '{}') as Record<string, string>))
      .toMatchObject({ 'ui.dark_depth': 'black' })

    await page.reload()
    await expect(root).toHaveAttribute('data-depth', 'black')
    await expect(black).toBeChecked()

    // The keyboard moves the choice too.
    await black.focus()
    await page.keyboard.press('ArrowLeft')
    await expect(pitch).toBeChecked()
    await expect(root).not.toHaveAttribute('data-depth', /./)

    // It only concerns dark mode.
    await pickOption(page.getByTestId('appearance-theme-light'))
    await expect(black).toBeDisabled()
  })

  for (const depth of ['pitch', 'black'] as const) {
    test(`cards and dialogs keep a visible edge at the ${depth} depth (${name})`, async ({ page }) => {
      await openShell(page, '/settings/personalization', { theme: 'dark', viewport, motion: 'off' })
      await pickOption(page.getByTestId(`appearance-depth-${depth}`))

      // A bordered card, and one that has only a shadow in light mode.
      await navigateShell(page, '/goals')
      expect(await edgeAgainstPage(page, page.locator('[data-goal-card]').first())).toBeGreaterThanOrEqual(MIN_EDGE)
      await navigateShell(page, '/discussions')
      expect(await edgeAgainstPage(page, page.locator('.post-card').first())).toBeGreaterThanOrEqual(depth === 'black' ? MIN_EDGE : MIN_FILL_EDGE)

      await navigateShell(page, '/home')
      await page.getByTestId('home-customize-btn').click()
      const customize = page.getByRole('dialog', { name: 'Customize Home' })
      await expect(customize).toBeVisible()
      // On a phone this one is a full screen, with no edge to show.
      if (name === 'desktop') await expectDialogStandsOff(page, customize, 'dark')
    })
  }
}

for (const viewport of [PHONE, DESKTOP]) {
  test(`a confirmation stands off a Full black page at ${viewport.width}px`, async ({ page }) => {
    await page.setViewportSize(viewport)
    await page.goto('/tests/desktop-ui/?screen=confirm-dialog&theme=dark')
    await page.locator('html').evaluate(root => { root.dataset.depth = 'black' })
    const dialog = page.getByRole('dialog', { name: 'Open this interview?' })
    await expect(dialog).toBeVisible()
    await expectDialogStandsOff(page, dialog, 'dark')
  })
}
