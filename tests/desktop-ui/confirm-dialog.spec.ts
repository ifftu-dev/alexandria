import { expect, test, type Page } from '@playwright/test'
import { expectDialogStandsOff } from './dialogElevation'

/** The open interview link question and its two actions, once it stands off the page. */
async function openDialog(page: Page, width: number, height: number, theme: 'light' | 'dark') {
  await page.setViewportSize({ width, height })
  await page.goto(`/tests/desktop-ui/?screen=confirm-dialog&theme=${theme}`)
  const dialog = page.getByRole('dialog', { name: 'Open this interview?' })
  await expect(dialog).toBeVisible()
  await page.waitForTimeout(400) // let the entrance finish
  await expectDialogStandsOff(page, dialog, theme)
  return {
    dialog: (await dialog.boundingBox())!,
    open: (await dialog.getByRole('button', { name: 'Open interview' }).boundingBox())!,
    cancel: (await dialog.getByRole('button', { name: 'Cancel' }).boundingBox())!,
  }
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme}: on a phone the dialog is an inset sheet with stacked actions, confirm on top`, async ({ page }) => {
    const { dialog, open, cancel } = await openDialog(page, 390, 844, theme)
    // Stands off every screen edge, at the bottom.
    expect(dialog.x).toBeGreaterThanOrEqual(12)
    expect(dialog.x + dialog.width).toBeLessThanOrEqual(390 - 12)
    const below = 844 - (dialog.y + dialog.height)
    expect(below).toBeGreaterThanOrEqual(12)
    expect(below).toBeLessThanOrEqual(24)
    // Both actions span the sheet; the confirming one is above Cancel.
    expect(open.y + open.height).toBeLessThanOrEqual(cancel.y)
    expect(Math.round(open.width)).toBe(Math.round(cancel.width))
    expect(open.width).toBeGreaterThan(dialog.width - 48)
    expect(open.height).toBeGreaterThanOrEqual(44)
  })

  test(`${theme}: on a desktop the dialog is a centred card with actions side by side`, async ({ page }) => {
    const { dialog, open, cancel } = await openDialog(page, 1280, 800, theme)
    expect(dialog.width).toBeLessThanOrEqual(28 * 16 + 1)
    expect(Math.abs(dialog.x + dialog.width / 2 - 640)).toBeLessThanOrEqual(1)
    expect(Math.abs(dialog.y + dialog.height / 2 - 400)).toBeLessThanOrEqual(2)
    expect(Math.round(open.y)).toBe(Math.round(cancel.y))
    expect(open.x).toBeGreaterThan(cancel.x + cancel.width)
  })
}

test('choosing an action answers the question', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/tests/desktop-ui/?screen=confirm-dialog')
  await page.getByRole('button', { name: 'Open interview' }).click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  expect(await page.evaluate(() => (window as unknown as { confirmDialogFixture: { answers: boolean[] } }).confirmDialogFixture.answers)).toEqual([true])
})
