import { test, expect } from '@playwright/test'
import { navigateShell, openShell } from './appShellHelpers'

for (const width of [360, 1600]) {
  for (const theme of ['light', 'dark'] as const) {
    test(`first guardian notebook at ${width}px in ${theme}`, async ({ page }) => {
      await openShell(page, '/home', { viewport: { width, height: width === 360 ? 800 : 940 }, theme, guardian: true })
      await page.evaluate(() => {
        const api = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args?: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__
        const invoke = api.invoke
        api.invoke = async (cmd, args) => cmd === 'guardian_list_links' ? [] : invoke(cmd, args)
      })
      await navigateShell(page, '/guardian')
      const linkChild = page.getByRole('button', { name: 'Link child', exact: true })
      const local = page.getByRole('link', { name: 'Create a local notebook' })
      await expect(linkChild).toBeInViewport()
      await expect(local).toHaveAttribute('href', /\/guardian\/local-child$/)
      await expect(local).toBeInViewport()
      await expect(page.getByRole('tab', { name: 'Notebooks' })).toHaveAttribute('aria-selected', 'true')
      expect(await page.locator('main').evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
      const preferences = page.getByRole('button', { name: 'Guardian viewing preferences' })
      await expect(preferences).toHaveAttribute('aria-expanded', 'false')
      await preferences.press('Enter')
      await expect(page.locator('#guardian-preferences').getByRole('checkbox')).toHaveCount(2)
      await preferences.press('Space')
      await expect(page.locator('#guardian-preferences')).toBeHidden()
      await linkChild.click()
      const tracker = page.getByTestId('guardian-activations')
      await expect(tracker.getByRole('heading', { name: "Enter your child's code" })).toBeVisible()
      await expect(tracker.getByRole('textbox', { name: 'Code' })).toBeFocused()
      await expect(page.getByRole('dialog')).toHaveCount(0)
    })
  }
}
