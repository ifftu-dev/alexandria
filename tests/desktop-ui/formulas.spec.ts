import { expect, test, type Page } from '@playwright/test'
import { openShell } from './appShellHelpers'

// TeX between dollar signs is drawn wherever people write, and nothing else is.

const noOverflow = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)

for (const [width, theme] of [[1280, 'light'], [360, 'dark']] as const) {
  test(`a Markdown lesson draws its formulas at ${width}px`, async ({ page }) => {
    await openShell(page, '/learn/course-sorting?element=reading-1', { viewport: { width, height: 844 }, theme, motion: 'off', extra: '&tex=1' })
    const lesson = page.locator('.reader-prose')
    await expect(lesson.getByRole('heading', { name: 'How long does bubble sort take?' })).toBeVisible()
    await expect(lesson.locator('math')).toHaveCount(11)
    await expect(lesson.locator('td math')).toHaveCount(4)
    await expect(lesson.locator('[data-drawn="false"]')).toHaveText([String.raw`$\frac{1}$`])
    await expect(lesson).toContainText('cost $5 one day and $10 the next')
    expect(await page.evaluate(() => document.fonts.ready.then(fonts => [...fonts].some(font => font.family.includes('STIX') && font.status === 'loaded')))).toBe(true)
    // A fraction really stacks, and the long sum scrolls in its own box.
    const fraction = lesson.locator('mfrac').first()
    const [over, under] = await Promise.all([fraction.locator(':scope > *').nth(0).boundingBox(), fraction.locator(':scope > *').nth(1).boundingBox()])
    expect(under!.y).toBeGreaterThan(over!.y + over!.height / 2)
    const long = lesson.locator('[data-formula="inline"]', { hasText: 'a20' })
    expect(await long.evaluate(el => el.getBoundingClientRect().right <= el.closest('.reader-prose')!.getBoundingClientRect().right + 1)).toBe(true)
    if (width === 360) expect(await long.evaluate(el => el.scrollWidth > el.clientWidth)).toBe(true)
    // Inline formulas sit on the line of the words around them.
    const offset = await lesson.locator('p', { hasText: 'Take a list' }).evaluate((p) => {
      const mark = document.createElement('span')
      mark.style.cssText = 'display:inline-block;width:1px;height:0'
      const first = p.querySelector('[data-formula]')!
      first.before(mark)
      const line = mark.getBoundingClientRect().bottom
      const glyph = first.querySelector('mi')!.getBoundingClientRect()
      return Math.min(Math.abs(glyph.bottom - line), Math.abs(glyph.top + glyph.height - line))
    })
    expect(offset).toBeLessThan(6)
    expect(await noOverflow(page)).toBe(true)
  })
}

test('a quiz question and its options draw their formulas', async ({ page }) => {
  await openShell(page, '/learn/course-mixed?element=quiz-mixed', { motion: 'off', extra: '&tex=1' })
  await expect(page.locator('mfrac').first()).toBeVisible()
  await expect(page.locator('button math')).toHaveCount(3)
})

test('a discussion draws formulas, and none can reach outside its own box', async ({ page }) => {
  await openShell(page, '/discussions/thread-peer', { viewport: { width: 390, height: 844 }, motion: 'off', extra: '&tex=1' })
  await expect(page.locator('[data-formula="block"] math').first()).toBeVisible()
  const moved = page.locator('[data-formula]', { hasText: 'Moved away' }).first()
  await expect(moved.locator('math')).toHaveCount(1)
  expect(await moved.evaluate(el => getComputedStyle(el).overflowX)).toBe('auto')
  expect(await noOverflow(page)).toBe(true)
})

test('the discussion list keeps formulas inside its two-line excerpts', async ({ page }) => {
  await openShell(page, '/discussions', { viewport: { width: 390, height: 844 }, motion: 'off', extra: '&tex=1' })
  await expect(page.locator('main [data-drawn="true"]').first()).toBeVisible()
  await expect(page.locator('main [data-formula="block"]')).toHaveCount(0)
})

for (const width of [1280, 390]) {
  test(`the lesson editor previews the lesson at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 900 })
    await page.goto('/tests/desktop-ui/?screen=course-editor')
    await page.locator('[data-outline-element]').first().click()
    const preview = page.locator('[data-lesson-preview]')
    const text = page.getByRole('textbox', { name: 'Lesson body (Markdown)' })
    await text.fill('# Area\n\nA circle has area $\\pi r^2$.')
    const narrow = !(await preview.isVisible())
    if (narrow) await page.getByRole('tab', { name: 'Preview' }).click()
    await expect(preview.getByRole('heading', { name: 'Area' })).toBeVisible()
    await expect(preview.locator('msup')).toBeVisible()
    if (narrow) await page.getByRole('tab', { name: 'Write' }).click()
    await text.fill('Now $x_1$')
    await expect(preview.locator('msub')).toHaveCount(1)
    await expect(preview.locator('msup')).toHaveCount(0)
    expect(await noOverflow(page)).toBe(true)
  })
}
