import { expect, test, type Locator, type Page } from '@playwright/test'
import { THEMES, openShell } from './appShellHelpers'

// A focused field shows a neutral edge, never the highlight colour. Buttons
// keep the highlight ring, and so do fields in high contrast.

const colours = (field: Locator) => field.evaluate((el) => {
  const probe = document.createElement('i')
  document.body.append(probe)
  const resolve = (value: string) => { probe.style.color = value; return getComputedStyle(probe).color }
  const names = ['--app-primary', '--app-ring'].map(name => resolve(`var(${name})`))
  probe.remove()
  const { borderColor, outlineColor, boxShadow } = getComputedStyle(el)
  return { used: `${borderColor} ${outlineColor} ${boxShadow}`, highlight: names }
})
async function isQuiet(field: Locator) {
  const { used, highlight } = await colours(field)
  for (const colour of highlight) expect(used).not.toContain(colour)
}
const settled = (page: Page) => page.addStyleTag({ content: '*, *::before, *::after { transition: none !important }' })

for (const theme of THEMES) {
  test(`focused fields stay neutral (${theme})`, async ({ page }) => {
    await openShell(page, '/settings/account', { theme, viewport: { width: 1280, height: 860 } })
    await settled(page)
    const search = page.getByRole('main').getByRole('textbox').or(page.getByRole('main').getByRole('searchbox')).first()
    const resting = await search.evaluate(el => getComputedStyle(el).borderColor)
    await search.click()
    await isQuiet(search)
    expect(await search.evaluate(el => getComputedStyle(el).borderColor)).not.toBe(resting)
    await page.evaluate(() => { document.documentElement.dataset.contrast = 'high' })
    const strong = await colours(search)
    expect(strong.used).toContain(strong.highlight[1])
  })
}

test('the search palette draws no box around its field', async ({ page }) => {
  await openShell(page, '/home', { viewport: { width: 1280, height: 860 } })
  await settled(page)
  await page.keyboard.press('Control+f')
  const field = page.getByRole('dialog').getByRole('combobox')
  await expect(field).toBeFocused()
  await expect(field).toHaveCSS('box-shadow', 'none')
  await isQuiet(field)
})
