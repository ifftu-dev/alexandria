import { expect, test, type Page } from '@playwright/test'

// The cover picker in the real course editor, over the fake host in
// `courseEditorBackend.ts`: the creator opens it from the cover beside the
// title, shuffles, picks a colour and a picture by mouse and by keyboard, and
// the drawn cover is saved through `update_course` and shown in the header.
// Checked in light and dark, at desktop and phone width.

interface CoverFixture {
  called: (command: string) => { command: string, args: { req?: { thumbnail_svg?: string } } }[]
}

const called = (page: Page, command: string) =>
  page.evaluate((name) => (window as unknown as { courseEditorFixture: CoverFixture }).courseEditorFixture.called(name), command)

const SIZES = [
  { name: 'desktop', width: 1280, height: 800 },
  { name: 'small phone', width: 360, height: 800 },
]

async function open(page: Page, theme: 'light' | 'dark') {
  await page.goto(`/tests/desktop-ui/?screen=course-editor&theme=${theme}`)
  await expect(page.locator('[data-outline-element]')).toHaveCount(2, { timeout: 15000 })
  await page.locator('[data-cover-open]').click()
  const picker = page.locator('[data-cover-picker]')
  await expect(picker).toBeVisible()
  return picker
}

for (const size of SIZES) {
  for (const theme of ['light', 'dark'] as const) {
    test(`a drawn cover is chosen and saved (${size.name}, ${theme})`, async ({ page }) => {
      await page.setViewportSize(size)
      const picker = await open(page, theme)
      const preview = picker.locator('[data-cover-preview]')
      const before = await preview.innerHTML()

      await picker.locator('[data-cover-shuffle]').click()
      await expect.poll(() => preview.innerHTML()).not.toBe(before)

      await picker.locator('[data-cover-palette="teal"]').click()
      await expect(preview.locator('rect').first()).toHaveAttribute('fill', '#195656')
      await picker.locator('[data-cover-motif="tree"]').click()
      await expect(preview).toHaveAttribute('aria-label', 'Cover preview: Tree, Teal')

      // Arrow keys move within the picture group.
      await picker.locator('[data-cover-motif="tree"] input').focus()
      await page.keyboard.press('ArrowRight')
      await expect(picker.locator('[data-cover-motif="network"] input')).toBeChecked()
      await expect(preview).toHaveAttribute('aria-label', 'Cover preview: Network, Teal')

      // Nothing scrolls sideways, and every control is a full touch target.
      const overflow = await page.locator('[data-cover-picker]').evaluate(el => el.scrollWidth - el.clientWidth)
      expect(overflow).toBeLessThanOrEqual(0)
      if (size.width < 640) {
        for (const target of await picker.locator('[data-cover-palette], [data-cover-motif], button').all()) {
          const box = await target.boundingBox()
          expect(box?.height ?? 0).toBeGreaterThanOrEqual(44)
        }
      }

      await picker.locator('[data-cover-use]').click()
      await expect(picker).toBeHidden()
      const [saved] = await called(page, 'update_course')
      const svg = saved?.args.req?.thumbnail_svg ?? ''
      expect(svg.startsWith('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 640 360"')).toBe(true)
      expect(svg).toContain('fill="#195656"')
      const header = page.locator('button[data-cover-open]')
      await expect(header.locator('svg rect').first()).toHaveAttribute('fill', '#195656')
      await expect(header).toHaveAccessibleName('Change cover')
    })
  }
}

test('a drawn cover can be removed', async ({ page }) => {
  const picker = await open(page, 'light')
  await picker.locator('[data-cover-use]').click()
  await page.locator('[data-cover-open]').click()
  await page.locator('[data-cover-remove]').click()
  await expect(page.locator('[data-cover-picker]')).toBeHidden()
  const calls = await called(page, 'update_course')
  expect(calls.map(call => call.args.req?.thumbnail_svg === '')).toEqual([false, true])
  await expect(page.locator('button[data-cover-open]')).toHaveAccessibleName('Add cover')
})
