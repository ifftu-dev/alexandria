import { expect, test, type Page } from '@playwright/test'

// Before publishing, an author sees what their lessons share with other
// courses. The panel warns and never blocks.

async function review(page: Page, matches: string, width = 1280, theme: 'light' | 'dark' = 'light') {
  await page.setViewportSize({ width, height: 844 })
  await page.goto(`/tests/desktop-ui/?screen=course-editor&theme=${theme}&matches=${matches}`)
  await page.getByRole('button', { name: /Review and publish|Review & publish/i }).first().click()
  return page.locator('[data-matches-panel]')
}

for (const [width, theme] of [[1280, 'light'], [360, 'dark']] as const) {
  test(`an author credits a matching course at ${width}px`, async ({ page }, info) => {
    const panel = await review(page, 'one', width, theme)
    await expect(panel).toContainText('412')
    const match = panel.locator('[data-open-match]')
    await expect(match).toHaveCount(1)
    await expect(match.locator('mark')).toHaveCount(2)
    await expect(match).toContainText('Leo Fischer')
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true)
    await panel.screenshot({ path: info.outputPath(`matches-${width}.png`) })
    await match.getByRole('button', { name: 'Add credit' }).click()
    await expect(match).toHaveCount(0)
    await expect(panel.locator('[data-credited-match]')).toContainText('Leo Fischer')
    await panel.screenshot({ path: info.outputPath(`credited-${width}.png`) })
  })
}

test('a long list opens three matches first, and publishing stays possible', async ({ page }) => {
  const panel = await review(page, 'many')
  await expect(panel.locator('[data-open-match]')).toHaveCount(3)
  await panel.getByRole('button', { name: 'Show all' }).click()
  await expect(panel.locator('[data-open-match]')).toHaveCount(5)
  await panel.getByRole('button', { name: 'I have permission' }).first().click()
  await expect(panel.locator('[data-credited-match]')).toHaveCount(1)
  await page.getByRole('checkbox').last().check()
  await page.getByRole('button', { name: /^Review & publish/ }).last().click()
  const question = page.getByRole('dialog')
  await expect(question).toContainText('4 matches with other courses have no credit yet.')
  await question.getByRole('button', { name: 'Cancel' }).click()
  await panel.getByRole('button', { name: 'Edit my lesson' }).first().click()
  await expect(page.locator('[data-lesson-credits-editor]')).toBeVisible()
})

test('an author hears when nothing matches, and when the check fails', async ({ page }) => {
  await expect((await review(page, 'none')).locator('[data-no-matches]')).toBeVisible()
  const panel = await review(page, 'failed')
  await expect(panel.getByRole('alert')).toBeVisible()
  await expect(panel).not.toContainText('matches_unavailable')
})
