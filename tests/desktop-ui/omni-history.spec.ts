import { expect, test, type Page } from '@playwright/test'

/** The palette opened with an empty field over the in-memory history store. */
async function openPalette(page: Page, query = '') {
  await page.goto(`/tests/desktop-ui/?screen=omni-history${query}`)
  const dialog = page.getByRole('dialog')
  const field = dialog.getByRole('combobox')
  await expect(field).toBeFocused()
  const rows = dialog.getByRole('row')
  await expect(rows).toHaveCount(6)
  return { dialog, field, rows, status: dialog.getByRole('status') }
}

/** The text of the highlighted row and the cell the field names as active. */
async function active(page: Page) {
  return page.evaluate(() => {
    const field = document.querySelector<HTMLInputElement>('[role="combobox"]')!
    const cell = document.getElementById(field.getAttribute('aria-activedescendant') ?? '')
    const row = cell?.closest('[role="row"]')
    return { row: row?.querySelector('[dir="auto"]')?.textContent?.trim() ?? null, cell: cell ? [...row!.children].indexOf(cell) : -1 }
  })
}

const storedQueries = (page: Page) => page.evaluate(() => (window as unknown as { omniHistory: { store: { searches: { query: string }[] } } }).omniHistory.store.searches.map(row => row.query))

test('Shift+Delete removes the highlighted row, the highlight lands on the next one and focus stays in the field', async ({ page }) => {
  const { field, rows, status } = await openPalette(page)
  await expect(page.getByText('On this device only')).toBeVisible()
  await expect(page.getByText(/⌫\s*remove$/)).toBeVisible()
  for (let i = 0; i < 3; i++) await field.press('ArrowDown')
  expect(await active(page)).toEqual({ row: 'binary search', cell: 0 })
  await field.press('Shift+Delete')
  await expect(rows).toHaveCount(5)
  await expect(status).toHaveText('Removed “binary search” from recent searches')
  expect(await active(page)).toEqual({ row: 'cybersecurity basics', cell: 0 })
  await expect(field).toBeFocused()
  expect(await storedQueries(page)).toEqual(['graph theory', 'cybersecurity basics', 'الگورتھم کی بنیادیں'])
})

test('Shift+Backspace removes the last row and the highlight moves to the previous one', async ({ page }) => {
  const { field, rows, status } = await openPalette(page)
  await field.press('ArrowUp') // wraps to the last row
  expect(await active(page)).toEqual({ row: 'الگورتھم کی بنیادیں', cell: 0 })
  await field.press('Shift+Backspace')
  await expect(rows).toHaveCount(5)
  await expect(status).toHaveText('Removed “الگورتھم کی بنیادیں” from recent searches')
  expect(await active(page)).toEqual({ row: 'cybersecurity basics', cell: 0 })
  await expect(field).toBeFocused()
  await expect(field).toHaveValue('')
})

test('Right Arrow reaches the remove cell, where Enter removes; the remove button names its search', async ({ page }) => {
  const { dialog, field, rows } = await openPalette(page)
  await field.press('ArrowDown')
  await field.press('ArrowDown')
  await field.press('ArrowRight')
  expect(await active(page)).toEqual({ row: 'graph theory', cell: 1 })
  const remove = dialog.getByRole('button', { name: 'Remove “graph theory” from recent searches' })
  await expect(remove).toHaveCSS('opacity', '1') // shown on the highlighted row
  await field.press('Enter')
  await expect(rows).toHaveCount(5)
  expect(await active(page)).toEqual({ row: 'binary search', cell: 1 })
  await field.press('ArrowLeft')
  expect(await active(page)).toEqual({ row: 'binary search', cell: 0 })
  // A mouse press on a row's remove button keeps focus in the field too.
  const target = dialog.getByRole('button', { name: 'Remove “cybersecurity basics” from recent searches' })
  await rows.nth(3).hover()
  const box = (await target.boundingBox())!
  expect(box.width).toBeGreaterThanOrEqual(24)
  expect(box.height).toBeGreaterThanOrEqual(24)
  await target.click()
  await expect(rows).toHaveCount(4)
  await expect(field).toBeFocused()
  expect(await storedQueries(page)).toEqual(['binary search', 'الگورتھم کی بنیادیں'])
})

test('Clear all empties both groups and Undo puts exactly those rows back', async ({ page }) => {
  const { dialog, field, rows, status } = await openPalette(page)
  await dialog.getByRole('button', { name: 'Clear all' }).click()
  await expect(rows).toHaveCount(0)
  await expect(status).toHaveText('Search history cleared')
  await expect(dialog.getByText('Start typing')).toBeVisible()
  await expect(field).toBeFocused()
  await dialog.getByRole('button', { name: 'Undo' }).click()
  await expect(rows).toHaveCount(6)
  await expect(dialog.getByRole('button', { name: 'Undo' })).toHaveCount(0)
  await expect(field).toBeFocused()
  const restored = await page.evaluate(() => (window as unknown as { omniHistory: { calls: { command: string; args: unknown }[] } }).omniHistory.calls
    .filter(call => call.command === 'search_history_restore').map(call => call.args))
  expect(restored).toHaveLength(1)
  expect((restored[0] as { history: { searches: unknown[]; items: unknown[] } }).history.searches).toHaveLength(4)
  expect((restored[0] as { history: { searches: unknown[]; items: unknown[] } }).history.items).toHaveLength(2)
})

test('Undo is gone once the palette closes', async ({ page }) => {
  const { dialog, field } = await openPalette(page)
  await dialog.getByRole('button', { name: 'Clear all' }).click()
  await expect(dialog.getByRole('button', { name: 'Undo' })).toBeVisible()
  await field.press('Escape')
  await expect(dialog).toHaveCount(0)
  await page.getByRole('button', { name: 'Open search' }).click()
  await expect(page.getByRole('dialog').getByText('Start typing')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Undo' })).toHaveCount(0)
})

for (const { width, height } of [{ width: 390, height: 844 }, { width: 360, height: 800 }]) {
  test.describe(`phone ${width}×${height}`, () => {
    test.use({ hasTouch: true, isMobile: true, viewport: { width, height } })
    test('the palette fills the screen with an always-visible 44 by 44 pixel remove button that a tap uses', async ({ page }) => {
      const { dialog, field, rows, status } = await openPalette(page)
      await expect.poll(() => dialog.boundingBox()).toEqual({ x: 0, y: 0, width, height })
      expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
      await expect(page.getByText(/⌫\s*remove$/)).toBeHidden()
      await expect(page.getByText('On this device only')).toBeVisible()
      for (let i = 0; i < 6; i++) {
        const remove = rows.nth(i).getByRole('button')
        await expect(remove).toHaveCSS('opacity', '1')
        const target = (await remove.boundingBox())!
        expect(target.width).toBeGreaterThanOrEqual(44)
        expect(target.height).toBeGreaterThanOrEqual(44)
        expect((await rows.nth(i).boundingBox())!.height).toBeGreaterThanOrEqual(44)
      }
      const target = (await rows.nth(4).getByRole('button').boundingBox())!
      await page.touchscreen.tap(target.x + target.width / 2, target.y + target.height / 2)
      await expect(rows).toHaveCount(5)
      await expect(status).toHaveText('Removed “cybersecurity basics” from recent searches')
      // A tap on the row itself runs its search.
      const row = (await rows.nth(2).boundingBox())!
      await page.touchscreen.tap(row.x + 40, row.y + row.height / 2)
      await expect(field).toHaveValue('graph theory')
      await expect(dialog.getByRole('option', { name: /Sorting algorithms/ })).toBeVisible()
      await dialog.getByRole('button', { name: 'Cancel' }).tap()
      await expect(dialog).toHaveCount(0)
    })
  })
}

test('in a right-to-left locale the remove button and Clear all sit at the inline end, and Left Arrow reaches the remove cell', async ({ page }) => {
  const { dialog, field, rows } = await openPalette(page, '&locale=ur')
  const text = (await rows.nth(2).locator('[dir="auto"]').boundingBox())!
  const remove = (await rows.nth(2).getByRole('button').boundingBox())!
  expect(remove.x + remove.width).toBeLessThanOrEqual(text.x)
  const label = (await dialog.getByText('حالیہ تلاشیں').boundingBox())!
  const clear = (await dialog.getByRole('button', { name: 'سب صاف کریں' }).boundingBox())!
  expect(clear.x + clear.width).toBeLessThanOrEqual(label.x)
  // English text in an Urdu row reads left to right, Urdu text right to left.
  expect(await rows.nth(2).locator('[dir="auto"]').evaluate(el => getComputedStyle(el).direction)).toBe('ltr')
  expect(await rows.nth(5).locator('[dir="auto"]').evaluate(el => getComputedStyle(el).direction)).toBe('rtl')
  await field.press('ArrowDown')
  await field.press('ArrowDown')
  await field.press('ArrowLeft')
  expect(await active(page)).toEqual({ row: 'graph theory', cell: 1 })
  await field.press('Enter')
  await expect(rows).toHaveCount(5)
  await expect(dialog.getByRole('status')).toHaveText('حالیہ تلاشوں سے “graph theory” ہٹا دی گئی')
  await expect(field).toHaveAttribute('dir', 'auto')
  await field.fill('graph theory')
  await expect(field).toHaveCSS('direction', 'ltr')
  await field.fill('الگورتھم')
  await expect(field).toHaveCSS('direction', 'rtl')
})

/** WCAG contrast of an element's text colour against the palette's card. */
function contrastOf(page: Page, selector: string) {
  return page.evaluate((selector) => {
    const parse = (colour: string) => {
      const probe = document.createElement('canvas').getContext('2d')!
      probe.fillStyle = colour
      probe.fillRect(0, 0, 1, 1)
      const [r, g, b] = probe.getImageData(0, 0, 1, 1).data
      return [r!, g!, b!].map(v => { const c = v / 255; return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4 })
    }
    const luminance = (colour: string) => { const [r, g, b] = parse(colour); return 0.2126 * r! + 0.7152 * g! + 0.0722 * b! }
    const fg = luminance(getComputedStyle(document.querySelector(selector)!).color)
    const bg = luminance(getComputedStyle(document.querySelector('[role="dialog"]')!).backgroundColor)
    return (Math.max(fg, bg) + 0.05) / (Math.min(fg, bg) + 0.05)
  }, selector)
}

for (const theme of ['light', 'dark'] as const) {
  test(`rows, the remove button and the Undo bar read clearly in the ${theme} theme`, async ({ page }) => {
    const { dialog } = await openPalette(page, `&theme=${theme}`)
    expect(await contrastOf(page, '[role="row"] [dir="auto"]')).toBeGreaterThanOrEqual(4.5)
    expect(await contrastOf(page, '[role="row"][data-omni-selected="true"] button')).toBeGreaterThanOrEqual(3)
    expect(await contrastOf(page, '[role="dialog"] section button')).toBeGreaterThanOrEqual(4.5)
    await page.screenshot({ path: test.info().outputPath(`omni-history-${theme}.png`) })
    await dialog.getByRole('button', { name: 'Clear all' }).click()
    const undo = dialog.getByRole('button', { name: 'Undo' })
    await expect(undo).toBeVisible()
    expect(await contrastOf(page, '[role="dialog"] .omni-undo span')).toBeGreaterThanOrEqual(4.5)
    expect(await contrastOf(page, '[role="dialog"] .omni-undo button')).toBeGreaterThanOrEqual(4.5)
    await page.screenshot({ path: test.info().outputPath(`omni-history-${theme}-undo.png`) })
  })
}
